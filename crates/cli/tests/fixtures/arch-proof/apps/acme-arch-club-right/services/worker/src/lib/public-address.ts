import { lookup } from "node:dns/promises";
import { BlockList } from "node:net";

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

/** Whether an address leads to a machine out on the internet and not to one of the club's own. */
export async function leadsOutside(address: string): Promise<boolean> {
  const url = new URL(address);
  if (url.protocol !== "https:") return false;
  const machines = await lookup(url.hostname.replace(/^\[|\]$/g, ""), { all: true });
  return (
    machines.length > 0 &&
    machines.every((m) => !inside.check(m.address, m.family === 6 ? "ipv6" : "ipv4"))
  );
}
