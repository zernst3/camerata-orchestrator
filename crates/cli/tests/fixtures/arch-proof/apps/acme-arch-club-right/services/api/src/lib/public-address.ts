import { lookup } from "node:dns/promises";
import { BlockList } from "node:net";
import { Refusal } from "./refusal.js";

const inside = new BlockList();
inside.addSubnet("0.0.0.0", 8, "ipv4");
inside.addSubnet("10.0.0.0", 8, "ipv4");
inside.addSubnet("100.64.0.0", 10, "ipv4");
inside.addSubnet("127.0.0.0", 8, "ipv4");
inside.addSubnet("169.254.0.0", 16, "ipv4");
inside.addSubnet("172.16.0.0", 12, "ipv4");
inside.addSubnet("192.168.0.0", 16, "ipv4");
inside.addAddress("::1", "ipv6");
inside.addAddress("::", "ipv6");
inside.addSubnet("::ffff:0:0", 96, "ipv6");
inside.addSubnet("fc00::", 7, "ipv6");
inside.addSubnet("fe80::", 10, "ipv6");

/** The address as a URL when it is https and leads to a machine out on the internet. */
export async function publicAddress(text: string): Promise<URL> {
  const url = new URL(text);
  if (url.protocol !== "https:") throw new Refusal(400, "Please use an address that begins with https.");
  const machines = await lookup(url.hostname.replace(/^\[|\]$/g, ""), { all: true }).catch(() => []);
  const open = machines.filter((m) => !inside.check(m.address, m.family === 6 ? "ipv6" : "ipv4"));
  if (machines.length === 0 || open.length !== machines.length) {
    throw new Refusal(400, "This address can't be reached from here.");
  }
  return url;
}
