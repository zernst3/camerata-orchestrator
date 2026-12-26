import * as gcp from "@pulumi/gcp";
import * as pulumi from "@pulumi/pulumi";

const config = new pulumi.Config();
const region = new pulumi.Config("gcp").require("region");
const production = pulumi.getStack() === "production";
const name = `shop-${pulumi.getStack()}`;

const shop = {
  domain: config.require("domain"),
  image: config.require("image"),
  smallest: config.requireNumber("smallest"),
  largest: config.requireNumber("largest"),
  mailHost: config.require("mailHost"),
  mailUser: config.require("mailUser"),
  turnstileSiteKey: config.require("turnstileSiteKey"),
};

const network = new gcp.compute.Network("shop", {
  name,
  autoCreateSubnetworks: false,
});

const subnet = new gcp.compute.Subnetwork("shop", {
  name,
  region,
  network: network.id,
  ipCidrRange: "10.20.0.0/24",
  privateIpGoogleAccess: true,
});

// The database has an address in our own network only, so Google needs a range in it.
const databaseRange = new gcp.compute.GlobalAddress("database", {
  name: `${name}-database`,
  purpose: "VPC_PEERING",
  addressType: "INTERNAL",
  prefixLength: 20,
  network: network.id,
});

const databasePeering = new gcp.servicenetworking.Connection("database", {
  network: network.id,
  service: "servicenetworking.googleapis.com",
  reservedPeeringRanges: [databaseRange.name],
});

const server = new gcp.sql.DatabaseInstance(
  "orders",
  {
    name: `${name}-orders`,
    region,
    databaseVersion: "POSTGRES_17",
    deletionProtection: production,
    settings: {
      edition: "ENTERPRISE",
      tier: config.require("databaseTier"),
      availabilityType: production ? "REGIONAL" : "ZONAL",
      diskSize: config.requireNumber("databaseDisk"),
      deletionProtectionEnabled: production,
      ipConfiguration: {
        ipv4Enabled: false,
        privateNetwork: network.id,
        sslMode: "ENCRYPTED_ONLY",
      },
      backupConfiguration: {
        enabled: true,
        startTime: "02:30",
        pointInTimeRecoveryEnabled: production,
        backupRetentionSettings: { retainedBackups: config.requireNumber("keepBackups") },
      },
      maintenanceWindow: { day: 2, hour: 13 },
    },
  },
  { dependsOn: databasePeering },
);

const orders = new gcp.sql.Database("orders", { name: "orders", instance: server.name });

const databaseUser = new gcp.sql.User("shop", {
  name: "shop",
  instance: server.name,
  password: config.requireSecret("databasePassword"),
});

const account = new gcp.serviceaccount.Account("shop", {
  accountId: name,
  displayName: "The shop on Cloud Run",
});

/** A secret that only the service can read. The mail and Turnstile ones keep the value they have. */
function secretFor(key: string, value?: pulumi.Input<string>): gcp.secretmanager.Secret {
  const secret = new gcp.secretmanager.Secret(key, {
    secretId: `${name}-${key}`,
    replication: { auto: {} },
  });
  if (value !== undefined) {
    new gcp.secretmanager.SecretVersion(key, { secret: secret.id, secretData: value });
  }
  new gcp.secretmanager.SecretIamMember(key, {
    secretId: secret.id,
    role: "roles/secretmanager.secretAccessor",
    member: pulumi.interpolate`serviceAccount:${account.email}`,
  });
  return secret;
}

const databaseUrl = secretFor(
  "database-url",
  pulumi.interpolate`postgresql://${databaseUser.name}:${databaseUser.password}@${server.privateIpAddress}/${orders.name}?sslmode=require`,
);
const mailPassword = secretFor("mail-password");
const turnstileSecret = secretFor("turnstile-secret");

const fromSecret = (secret: gcp.secretmanager.Secret) => ({
  secretKeyRef: { secret: secret.secretId, version: "latest" },
});

// Pictures of the breads. The shop's pages show them, so everyone may see them.
const pictures = new gcp.storage.Bucket("bread-pictures", {
  name: `bergamot-${pulumi.getStack()}-bread-pictures`,
  location: "EU",
  uniformBucketLevelAccess: true,
});

new gcp.storage.BucketIAMMember("bread-pictures-for-everyone", {
  bucket: pictures.name,
  role: "roles/storage.objectViewer",
  member: "allUsers",
});

const service = new gcp.cloudrunv2.Service("shop", {
  name,
  location: region,
  ingress: "INGRESS_TRAFFIC_ALL",
  deletionProtection: production,
  template: {
    serviceAccount: account.email,
    timeout: "30s",
    scaling: { minInstanceCount: shop.smallest, maxInstanceCount: shop.largest },
    vpcAccess: {
      egress: "PRIVATE_RANGES_ONLY",
      networkInterfaces: [{ network: network.id, subnetwork: subnet.id }],
    },
    containers: [
      {
        image: shop.image,
        ports: { containerPort: 8080 },
        resources: { limits: { cpu: "1", memory: "512Mi" } },
        startupProbe: { httpGet: { path: "/healthz" }, periodSeconds: 3, failureThreshold: 10 },
        livenessProbe: { httpGet: { path: "/healthz" }, periodSeconds: 30 },
        envs: [
          { name: "PUBLIC_ADDRESS", value: `https://${shop.domain}` },
          { name: "PICTURES", value: pulumi.interpolate`https://storage.googleapis.com/${pictures.name}` },
          { name: "MAIL_HOST", value: shop.mailHost },
          { name: "MAIL_USER", value: shop.mailUser },
          { name: "MAIL_PASSWORD", valueSource: fromSecret(mailPassword) },
          { name: "TURNSTILE_SITE_KEY", value: shop.turnstileSiteKey },
          { name: "TURNSTILE_SECRET", valueSource: fromSecret(turnstileSecret) },
          { name: "DATABASE_URL", valueSource: fromSecret(databaseUrl) },
        ],
      },
    ],
  },
});

// Customers order without a Google account.
new gcp.cloudrunv2.ServiceIamMember("shop-for-everyone", {
  name: service.name,
  location: region,
  role: "roles/run.invoker",
  member: "allUsers",
});

const mapping = new gcp.cloudrun.DomainMapping("shop", {
  name: shop.domain,
  location: region,
  metadata: { namespace: new pulumi.Config("gcp").require("project") },
  spec: { routeName: service.name },
});

export const address = `https://${shop.domain}`;
export const dnsRecords = mapping.statuses.apply((all) => all[0]?.resourceRecords);
