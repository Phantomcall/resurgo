import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The status API only listens on the computer that runs Resurgo. Bring it here with: ssh -L 7600:127.0.0.1:7600 SERVER
const proxy = { "/v1": `http://127.0.0.1:${process.env.API ?? 7600}` };

export default defineConfig({ base: "./", plugins: [react()], server: { proxy }, preview: { proxy } });
