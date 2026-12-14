import { exports } from "cloudflare:workers";
import { expect, it, vi } from "vite-plus/test";
import worker from "../src/index";

const site = "https://dl.roder.sh";
it("serves a page to browsers and a script to curl", async () => {
	const page = await exports.default.fetch(site);
	expect(page.headers.get("content-type")).toContain("text/html");
	const html = await page.text();
	expect(html).toContain("Copy command");
	expect(html).toContain('href="/install/windows.exe"');
	const curl = await exports.default.fetch(site, { headers: { "User-Agent": "curl/8.0" } });
	expect(await curl.text()).toBe(await (await exports.default.fetch(site + "/install")).text());
});
it("only redirects to a completed Windows installer on a stable Flash release", async () => {
	const name = "Roder-Flash-Setup-x64.exe";
	const asset = { name, size: 123, state: "uploaded" };
	const previous = { tag_name: "roder-gpui/v1.0.0", assets: [asset] };
	const releases = [
		{ ...previous, tag_name: "roder/v1.0.1" },
		{ ...previous, tag_name: "roder-gpui/v1.0.4", draft: true },
		{ ...previous, tag_name: "roder-gpui/v1.0.3", prerelease: true },
		{ tag_name: "roder-gpui/v1.0.2", assets: [{ ...asset, state: "new" }] },
		{ tag_name: "roder-gpui/v1.0.1", assets: [{ ...asset, size: 0 }] },
	];
	const request = new Request(site + "/install/windows.exe");
	try {
		vi.stubGlobal("fetch", async () => Response.json(releases));
		expect((await worker.fetch(request)).status).toBe(503);
		releases.push(previous);
		const result = await worker.fetch(request);
		expect(result.status).toBe(302);
		expect(result.headers.get("location")).toBe(
			"https://github.com/RoderAI/roder/releases/download/roder-gpui/v1.0.0/" + name,
		);
	} finally {
		vi.unstubAllGlobals();
	}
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
