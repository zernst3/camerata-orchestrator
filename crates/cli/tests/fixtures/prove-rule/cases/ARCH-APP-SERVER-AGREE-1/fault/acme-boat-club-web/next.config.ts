import type { NextConfig } from "next";

const clubApi = process.env.CLUB_API_URL;
if (!clubApi) {
  throw new Error("CLUB_API_URL is not set");
}

const config: NextConfig = {
  // The harbour data comes straight from the club's own server.
  async rewrites() {
    return [{ source: "/club/:path*", destination: `${clubApi}/v1/:path*` }];
  },
};

export default config;
