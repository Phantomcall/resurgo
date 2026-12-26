import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The status API listens on ctl-0 only. Bring it here with: ssh -L 7600:127.0.0.1:7600 ctl-0
const proxy = { "/v1": `http://127.0.0.1:${process.env.API ?? 7600}` };

export default defineConfig({ base: "./", plugins: [react()], server: { proxy }, preview: { proxy } });
