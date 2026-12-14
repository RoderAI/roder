import { exports } from "cloudflare:workers";
import { expect, it } from "vite-plus/test";

const site = "https://dl.roder.sh";
it("serves a page to browsers and a script to curl", async () => {
	const page = await exports.default.fetch(site);
	expect(page.headers.get("content-type")).toContain("text/html");
	expect(await page.text()).toContain("Copy command");
	const curl = await exports.default.fetch(site, { headers: { "User-Agent": "curl/8.0" } });
	expect(await curl.text()).toBe(await (await exports.default.fetch(site + "/install")).text());
});
for (const product of ["cli", "flash", "both"]) {
	it("assembles the " + product + " installer", async () => {
		const res = await exports.default.fetch(site + "/install/" + product);
		expect(res.headers.get("content-type")).toContain("text/plain");
		const body = await res.text();
		expect(body.startsWith("#!/usr/bin/env bash")).toBe(true);
		expect(body).toContain("local product=" + product);
		expect(body).toContain("RODER_DOWNLOAD_BASE_URL");
		expect(body).toContain("import hashlib");
		expect(body).not.toMatch(/# (CLI|ARCH)_INSTALLER|DEFAULT_PRODUCT/);
	});
}
it("limits install paths and methods", async () => {
	expect((await exports.default.fetch(site + "/install/random")).status).toBe(404);
	expect((await exports.default.fetch(site + "/install", { method: "POST" })).status).toBe(405);
	expect(await (await exports.default.fetch(site + "/install", { method: "HEAD" })).text()).toBe(
		"",
	);
});
