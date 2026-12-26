terraform {
  required_version = ">= 1.10"

  required_providers {
    kubernetes = {
      source  = "hashicorp/kubernetes"
      version = "~> 2.38"
    }
  }

  backend "s3" {
    bucket       = "hollin-press-terraform"
    key          = "newsletter.tfstate"
    region       = "eu-central-1"
    encrypt      = true
    use_lockfile = true
  }
}

provider "kubernetes" {
  config_path    = var.kubeconfig
  config_context = "hollin-press-production"
}

variable "kubeconfig" {
  type        = string
  description = "The file with the access to the cluster, on the machine that runs Terraform."
}

variable "newsletter_version" {
  type        = string
  description = "The version of the newsletter's image, such as 4.1.0."
}

variable "backup" {
  type        = map(string)
  sensitive   = true
  description = "database_url, access_key_id and secret_access_key of the nightly backup."
}

variable "web" {
  type        = map(string)
  sensitive   = true
  description = "secret_key and mail_key of the newsletter."
}

locals {
  registry = "registry.hollinpress.example"
  labels = {
    "app.kubernetes.io/part-of"    = "newsletter"
    "app.kubernetes.io/managed-by" = "terraform"
  }
}

resource "kubernetes_namespace_v1" "newsletter" {
  metadata {
    name   = "newsletter"
    labels = local.labels
  }
}

# Every night the subscribers, issues and orders are written to a bucket at AWS. The database
# itself is at Supabase.
resource "kubernetes_secret_v1" "backup" {
  metadata {
    name      = "backup"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = local.labels
  }

  data = {
    DATABASE_URL          = "postgresql://backup_reader.hollinpressnewslettr:heron-on-the-weir-at-dusk@aws-0-eu-central-1.pooler.supabase.com:5432/postgres"
    AWS_REGION            = "eu-central-1"
    AWS_ACCESS_KEY_ID     = var.backup["access_key_id"]
    AWS_SECRET_ACCESS_KEY = var.backup["secret_access_key"]
  }
}

resource "kubernetes_cron_job_v1" "backup" {
  metadata {
    name      = "backup"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = local.labels
  }

  spec {
    schedule                      = "20 2 * * *"
    timezone                      = "Etc/UTC"
    concurrency_policy            = "Forbid"
    successful_jobs_history_limit = 3
    failed_jobs_history_limit     = 7

    job_template {
      metadata {
        labels = local.labels
      }
      spec {
        backoff_limit           = 2
        active_deadline_seconds = 3600

        template {
          metadata {
            labels = local.labels
          }
          spec {
            restart_policy                  = "Never"
            automount_service_account_token = false

            container {
              name  = "backup"
              image = "${local.registry}/backup:1.8.0"
              args  = ["--bucket", "hollin-press-backups", "--keep-days", "30"]

              env_from {
                secret_ref {
                  name = kubernetes_secret_v1.backup.metadata[0].name
                }
              }

              resources {
                requests = { cpu = "100m", memory = "128Mi" }
                limits   = { memory = "512Mi" }
              }

              security_context {
                run_as_non_root            = true
                allow_privilege_escalation = false
                read_only_root_filesystem  = true
              }
            }
          }
        }
      }
    }
  }
}

resource "kubernetes_secret_v1" "web" {
  metadata {
    name      = "web"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = local.labels
  }

  data = {
    SUPABASE_SECRET_KEY = var.web["secret_key"]
    MAIL_KEY            = var.web["mail_key"]
  }
}

# The server puts these three into the page that readers open.
resource "kubernetes_config_map_v1" "web" {
  metadata {
    name      = "web"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = local.labels
  }

  data = {
    SITE_ORIGIN              = "https://letters.hollinpress.example"
    SUPABASE_URL             = "https://hollinpressnewslettr.supabase.co"
    SUPABASE_PUBLISHABLE_KEY = "sb_publishable_R4tn8LwYc2ZpKd7VhQ5xGm_J3bTfNs9"
  }
}

resource "kubernetes_deployment_v1" "web" {
  metadata {
    name      = "web"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = merge(local.labels, { "app.kubernetes.io/name" = "web" })
  }

  spec {
    replicas = 2

    selector {
      match_labels = { "app.kubernetes.io/name" = "web" }
    }

    template {
      metadata {
        labels = merge(local.labels, { "app.kubernetes.io/name" = "web" })
      }
      spec {
        automount_service_account_token = false

        container {
          name  = "web"
          image = "${local.registry}/newsletter:${var.newsletter_version}"

          port {
            container_port = 8080
          }

          env_from {
            config_map_ref {
              name = kubernetes_config_map_v1.web.metadata[0].name
            }
          }
          env_from {
            secret_ref {
              name = kubernetes_secret_v1.web.metadata[0].name
            }
          }

          readiness_probe {
            http_get {
              path = "/healthz"
              port = 8080
            }
            period_seconds = 10
          }

          liveness_probe {
            http_get {
              path = "/healthz"
              port = 8080
            }
            initial_delay_seconds = 15
            period_seconds        = 20
          }

          resources {
            requests = { cpu = "100m", memory = "192Mi" }
            limits   = { memory = "384Mi" }
          }

          security_context {
            run_as_non_root            = true
            allow_privilege_escalation = false
          }
        }
      }
    }
  }
}

resource "kubernetes_service_v1" "web" {
  metadata {
    name      = "web"
    namespace = kubernetes_namespace_v1.newsletter.metadata[0].name
    labels    = local.labels
  }

  spec {
    selector = { "app.kubernetes.io/name" = "web" }

    port {
      port        = 80
      target_port = 8080
    }
  }
}
