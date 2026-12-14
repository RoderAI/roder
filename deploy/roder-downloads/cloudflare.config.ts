import { defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

export default defineConfig({
	worker: {
		name: "roder-downloads",
		compatibilityDate: "2026-12-08",
		entrypoint,
		workersDev: false,
		previewUrls: false,
		triggers: ["/", "/install", "/install.sh", "/install/*"].map((path) =>
			triggers.fetch({ pattern: "dl.roder.sh" + path, zone: "roder.sh" }),
		),
	},
});
