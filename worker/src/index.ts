/**
 * PicoCover Proxy Worker
 *
 * Cloudflare Worker that proxies image requests for Nintendo DS and Game Boy Advance game covers.
 * - Fetches NDS covers from GameTDB API (supports EN, US, EU, JP regions)
 * - Fetches GBA covers from Cloudflare R2 (supports EN, US, EU, JP regions)
 * - Provides CORS headers for browser access from any origin
 * - Falls back to the cover of the same game from another region
 * - Caches images in KV storage for 7 days
 * - Returns X-Cache header indicating HIT/MISS
 *
 * Routes:
 * - GET /nds/{gameid} - Fetch Nintendo DS cover from GameTDB API
 * - GET /gba/{gameid} - Fetch Game Boy Advance cover from Cloudflare R2
 *   Both accept ?regions=FR,EN to try these regions first
 * - GET /stats - Get analytics stats
 *
 * Deploy: npm run deploy
 * Dev: npm run dev (runs on http://localhost:8787/)
 * Learn more at https://developers.cloudflare.com/workers/
 * @author Scaletta
 */

const REGIONS = ["EN", "US", "EU", "JA", "FR", "DE", "IT", "ES", "NL", "PT", "KO"]; // Supported regions for GameTDB covers

// GameTDB region that matches the last letter of a game code
const NATIVE_REGION: Record<string, string> = {
	E: "US", J: "JA", P: "EN", X: "EN", Y: "EN", U: "EN", F: "FR", D: "DE", I: "IT", S: "ES", H: "NL", K: "KO"
};

const CACHE_TTL = 2628000; // 30 days in seconds
const NOT_FOUND_TTL = 3600; // 1 hour in seconds, so that newly added covers show up soon
const ANALYTICS_TTL = 2592000; // 30 days in seconds (unique user retention)

const corsHeaders = {
	"Access-Control-Allow-Origin": "*",
	"Access-Control-Allow-Methods": "GET, HEAD, OPTIONS",
	"Access-Control-Allow-Headers": "Content-Type"
};

const defaultHeaders = {
	"Cache-Control": `public, max-age=${CACHE_TTL}`,
	...corsHeaders
};

const jsonHeaders = {
	"Content-Type": "application/json",
	...defaultHeaders
};

export default {
	async fetch(request, env, ctx): Promise<Response> {
		const url = new URL(request.url);

		if (url.pathname === "/stats") {
			return handleStats(request, env);
		}

		// Parse route: /nds/{gameid} or /gba/{gameid}
		const pathParts = url.pathname.split("/").filter(p => p.length > 0);
		const platform = pathParts[0]?.toLowerCase();
		const gameId = pathParts[1]?.toUpperCase();

		// Validate platform
		if (!platform || !["nds", "gba"].includes(platform)) {
			return new Response(
				JSON.stringify({ error: "Invalid platform. Must be /nds/{gameid} or /gba/{gameid}" }),
				{ status: 400, headers: jsonHeaders }
			);
		}

		if (!gameId) {
			return new Response(JSON.stringify({ error: "gameId is required" }), { status: 400, headers: jsonHeaders });
		}

		if (gameId.length !== 4) {
			return new Response(JSON.stringify({ error: "Invalid gameId. Must be exactly 4 characters." }), { status: 400, headers: jsonHeaders });
		}

		const preferredRegions = parseRegions(url.searchParams.get("regions"));
		const regions = regionOrder(gameId, preferredRegions);

		// Create cache key with platform prefix; a preferred order can lead to a different cover
		const cacheKey = [platform, gameId, ...preferredRegions].join(":");

		// Try KV cache first
		if (env.IMAGE_CACHE) {
			const cached = await env.IMAGE_CACHE.get(cacheKey, "arrayBuffer");
			if (cached) {
				console.log(`Cache hit for ${cacheKey}`);
				trackDownload(request, env, ctx);
				return new Response(cached, {
					headers: {
						"Content-Type": "image/jpeg",
						"Cache-Control": `public, max-age=${CACHE_TTL}`,
						"X-Cache": "HIT",
						...corsHeaders
					}
				});
			}
		}

		// Fetch based on platform: NDS from GameTDB, GBA from R2 bucket (with ScreenScraper fallback)
		let result: ArrayBuffer | null = null;
		
		if (platform === "nds") {
			result = await fetchCoverFromGameTdb(gameId, platform, regions);
		} else if (platform === "gba") {
			// Try R2 bucket first
			if (env.GBA_COVERS) {
				try {
					const cover = await findGbaCover(env.GBA_COVERS, gameId, regions);
					if (cover) {
						console.log(`R2 hit for ${cover.key}`);
						const buffer = await cover.arrayBuffer();
						trackDownload(request, env, ctx);
						return new Response(buffer, {
							headers: {
								"Content-Type": `image/${cover.key.endsWith(".png") ? "png" : "jpeg"}`,
								"Cache-Control": `public, max-age=${CACHE_TTL}`,
								"X-Cache": "R2",
								...corsHeaders
							}
						});
					}
				} catch (error) {
					console.error(`R2 lookup failed for ${gameId}:`, error);
				}
			}
			//TODO: Fall back to ScreenScraper
			//result = await fetchCoverFromScreenScraper(gameId, platform, env);
		}

		if (result) {
			// Store in KV cache
			if (env.IMAGE_CACHE) {
				ctx.waitUntil(env.IMAGE_CACHE.put(cacheKey, result, { expirationTtl: CACHE_TTL }));
			}

			trackDownload(request, env, ctx);
			return new Response(result, {
				headers: {
					"Content-Type": "image/jpeg",
					"Cache-Control": `public, max-age=${CACHE_TTL}`,
					"X-Cache": "MISS",
					...corsHeaders
				}
			});
		}

		return new Response(
			JSON.stringify({ error: `Cover not found for ${platform.toUpperCase()} game`, gameId, platform }),
			{ status: 404, headers: { ...jsonHeaders, "Cache-Control": `public, max-age=${NOT_FOUND_TTL}` } }
		);
	},
} satisfies ExportedHandler<Env>;

/* TODO: Re-enable ScreenScraper fallback for GBA covers. If i ever receive approval to use their API again...

async function fetchCoverFromScreenScraper(gameId: string, platform: string, env: Env): Promise<ArrayBuffer | null> {
	const devid = env.SCREENSCRAPER_DEVID || "";
	const devpassword = env.SCREENSCRAPER_DEVPASS || "";
	const softwarename = "PicoCover";
	
	if (!devid || !devpassword) {
		console.error("ScreenScraper credentials not configured");
		return null;
	}

	// System IDs: NDS = 15, GBA = 12
	const systemeid = platform === "nds" ? "15" : "12";

	const apiUrl = new URL("https://www.screenscraper.fr/api2/jeuInfos.php");
	apiUrl.searchParams.set("devid", devid);
	apiUrl.searchParams.set("devpassword", devpassword);
	apiUrl.searchParams.set("softwarename", softwarename);
	apiUrl.searchParams.set("output", "json");
	apiUrl.searchParams.set("romtype", "rom");
	apiUrl.searchParams.set("systemeid", systemeid);
	apiUrl.searchParams.set("romnom", gameId);

	try {
		const response = await fetch(apiUrl.toString());
		
		if (!response.ok) {
			console.error(`ScreenScraper API error: ${response.status}`);
			return null;
		}

		const data = await response.json() as any;
		
		// Check for API errors
		if (data.response?.error) {
			console.error(`ScreenScraper error: ${data.response.error}`);
			return null;
		}

		// Get box-2D (front cover) media
		const medias = data.response?.jeu?.medias;
		if (!medias || !Array.isArray(medias)) {
			return null;
		}

		// Find box-2D (front cover) with highest resolution
		const boxCover = medias
			.filter((m: any) => m.type === "box-2D")
			.sort((a: any, b: any) => (b.resolution || 0) - (a.resolution || 0))[0];

		if (!boxCover?.url) {
			return null;
		}

		// Fetch the actual image
		const imageResponse = await fetch(boxCover.url);
		if (imageResponse.ok) {
			return await imageResponse.arrayBuffer();
		}
	} catch (error) {
		console.error(`ScreenScraper fetch error: ${error}`);
	}

	return null;
} 
	*/

/** Known regions from a comma-separated list, without duplicates */
function parseRegions(value: string | null): string[] {
	const requested = (value ?? "").toUpperCase().split(",").map(region => region.trim());
	return [...new Set(requested)].filter(region => REGIONS.includes(region));
}

/** The preferred regions, then the region of the game itself, then all others */
function regionOrder(gameId: string, preferred: string[]): string[] {
	const native = NATIVE_REGION[gameId[3]];
	return [...new Set([...preferred, ...(native ? [native] : []), ...REGIONS])];
}

// Regions whose folders also hold covers for the common European game code (P)
const EUROPEAN_REGIONS = ["EU", "FR", "DE", "IT", "ES", "NL", "PT"];

/**
 * Codes of the same game in other regions, in region order.
 * The first three characters name the game, the fourth its region.
 */
function siblingCovers(gameId: string, regions: string[]): { region: string; gameId: string }[] {
	return regions
		.flatMap(region => Object.keys(NATIVE_REGION)
			.filter(letter => NATIVE_REGION[letter] === region)
			.concat(EUROPEAN_REGIONS.includes(region) ? ["P"] : [])
			.map(letter => ({ region, gameId: gameId.slice(0, 3) + letter })))
		.filter(sibling => sibling.gameId !== gameId);
}

async function fetchCoverFromGameTdb(gameId: string, platform: string, regions: string[]): Promise<ArrayBuffer | null> {
	const platformPath = platform === "nds" ? "ds" : "gba";
	const candidates = [
		...regions.map(region => ({ region, gameId })),
		...siblingCovers(gameId, regions)
	];

	for (const candidate of candidates) {
		const target = `https://art.gametdb.com/${platformPath}/cover/${candidate.region}/${candidate.gameId}.jpg`;
		const res = await fetch(target);

		if (res.ok) {
			return await res.arrayBuffer();
		}
	}

	return null;
}

/** Find the cover of a game in the bucket, or else the cover of the same game from another region */
async function findGbaCover(bucket: R2Bucket, gameId: string, regions: string[]): Promise<R2ObjectBody | null> {
	// Covers might be .png or .jpg, with or without the gba/ prefix
	const extensions = [".png", ".jpg", ".jpeg"];
	const paths = (code: string) => extensions.flatMap(ext => [`${code}${ext}`, `gba/${code}${ext}`]);

	for (const path of paths(gameId)) {
		const cover = await bucket.get(path);
		if (cover) return cover;
	}

	const game = gameId.slice(0, 3);
	const listings = await Promise.all([game, `gba/${game}`].map(prefix => bucket.list({ prefix })));
	const available = new Set(listings.flatMap(listing => listing.objects.map(object => object.key)));
	const match = siblingCovers(gameId, regions)
		.flatMap(sibling => paths(sibling.gameId))
		.find(path => available.has(path));
	return match ? bucket.get(match) : null;
}

async function handleStats(request: Request, env: Env): Promise<Response> {
	if (!env.ANALYTICS) {
		return new Response(JSON.stringify({ error: "Analytics not configured" }), { status: 501, headers: jsonHeaders });
	}

	const url = new URL(request.url);
	const token = url.searchParams.get("token") || request.headers.get("Authorization")?.replace(/^Bearer\s+/i, "");
	if (env.STATS_TOKEN && token !== env.STATS_TOKEN) {
		return new Response(JSON.stringify({ error: "Unauthorized" }), { status: 401, headers: jsonHeaders });
	}

	const downloadsTotal = parseInt((await env.ANALYTICS.get("stats:downloads:total")) || "0", 10);
	const uniqueUsers = parseInt((await env.ANALYTICS.get("stats:users:total")) || "0", 10);

	return new Response(
		JSON.stringify({ downloadsTotal, uniqueUsers }),
		{ status: 200, headers: jsonHeaders }
	);
}

function trackDownload(request: Request, env: Env, ctx: ExecutionContext) {
	if (!env.ANALYTICS) return;

	ctx.waitUntil((async () => {
		await incrementCounter(env.ANALYTICS, "stats:downloads:total");

		const userKey = await getUserKey(request);
		if (!userKey) return;

		const uniqueKey = `stats:users:unique:${userKey}`;
		const existing = await env.ANALYTICS.get(uniqueKey);
		if (!existing) {
			await env.ANALYTICS.put(uniqueKey, "1", { expirationTtl: ANALYTICS_TTL });
			await incrementCounter(env.ANALYTICS, "stats:users:total");
		}
	})());
}

async function incrementCounter(kv: KVNamespace, key: string) {
	const current = parseInt((await kv.get(key)) || "0", 10);
	await kv.put(key, String(current + 1));
}

async function getUserKey(request: Request): Promise<string | null> {
	const ip = request.headers.get("CF-Connecting-IP") || request.headers.get("X-Forwarded-For") || "";
	const ua = request.headers.get("User-Agent") || "";
	if (!ip && !ua) return null;

	const data = new TextEncoder().encode(`${ip}|${ua}`);
	const hash = await crypto.subtle.digest("SHA-256", data);
	return [...new Uint8Array(hash)].map(b => b.toString(16).padStart(2, "0")).join("");
}
