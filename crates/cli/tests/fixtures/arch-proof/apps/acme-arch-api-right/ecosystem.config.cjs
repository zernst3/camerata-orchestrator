module.exports = {
  apps: [
    {
      name: "acme-desk-api",
      script: "src/server.js",
      instances: "max",
      exec_mode: "cluster",
      // Longer than the ten seconds the server gives its running requests.
      kill_timeout: 12000,
      env: {
        NODE_ENV: "production",
      },
    },
  ],
};
