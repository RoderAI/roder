/// <reference types="vite/client" />
import page from "./page.html?raw";
import script from "./install.sh?raw";
import cli from "../../../scripts/install-roder.sh?raw";
import arch from "../../../scripts/install-arch.py?raw";

const mac = "Roder-Flash-aarch64-apple-darwin.zip";
const windows = "Roder-Flash-Setup-x64.exe";
async function flashDownload(filename: string) {
	const releases = "https://api.github.com/repos/RoderAI/roder/releases?per_page=100";
	let tag = filename === mac ? "roder-gpui/v0.1.26" : null;
	try {
		const response = await fetch(releases, {
			headers: { "User-Agent": "Roder-downloads" },
			cf: { cacheTtl: 300, cacheEverything: true },
			signal: AbortSignal.timeout(4500),
		});
		if (response.ok) {
			const rows = await response.json<
				{
					tag_name: string;
					draft: boolean;
					prerelease: boolean;
					assets: { name: string; state: string; size: number }[];
				}[]
			>();
			const release = rows.find(
				(r) =>
					!r.draft &&
					!r.prerelease &&
					/^roder-gpui\/v\d+\.\d+\.\d+$/.test(r.tag_name) &&
					r.assets.some((a) => a.name === filename && a.state === "uploaded" && a.size > 0),
			);
			if (release) tag = release.tag_name;
		}
	} catch {
		/* Only the Mac archive has a known fallback. */
	}
	if (!tag)
		return new Response("Windows setup is temporarily unavailable. Please try again later.", {
			status: 503,
			headers: { "Retry-After": "300", "Cache-Control": "no-store" },
		});
	return Response.redirect(
		"https://github.com/RoderAI/roder/releases/download/" + tag + "/" + filename,
		302,
	);
}

const installer = script
	.replace("# CLI_INSTALLER", () => cli)
	.replace("# ARCH_INSTALLER", () => arch);
export default {
	async fetch(request: Request): Promise<Response> {
		const path = new URL(request.url).pathname;
		if (!["GET", "HEAD"].includes(request.method))
			return new Response(null, { status: 405, headers: { Allow: "GET, HEAD" } });
		if (path === "/install/mac.zip") return flashDownload(mac);
		if (path === "/install/windows.exe") return flashDownload(windows);
		const browser =
			path === "/" && !/^(curl|Wget)\//i.test(request.headers.get("user-agent") ?? "");
		const match = /^\/install\/(flash|both|cli)$/.exec(path);
		if (!match && !["/", "/install", "/install.sh"].includes(path))
			return new Response("Not found", { status: 404 });
		const body = browser ? page : installer.replace("DEFAULT_PRODUCT", match?.[1] ?? "cli");
		return new Response(request.method === "HEAD" ? null : body, {
			headers: {
				"Content-Type": browser ? "text/html; charset=utf-8" : "text/plain; charset=utf-8",
				"Cache-Control": "no-store",
				Vary: "User-Agent",
				"X-Content-Type-Options": "nosniff",
				"Content-Security-Policy":
					"default-src 'none'; img-src https://roder.sh; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
			},
		});
	},
} satisfies ExportedHandler;
