local rewrite, released, requested
local intercepts = {}
local network
astral = {
	log = function() end,
	i18n = {
		t = |key| -> key,
	},
	discord = {
		me = || -> "42",
	},
	json = {
		decode = function(text)
			if text == "catalog" then
				return { badges = { { badge_id = 22 } } }
			end
			return { badges = { { id = "discord-badge" } } }
		end,
		encode = |value| -> value,
		array = || -> {},
	},
	net = {
		HOLD = "hold",
		intercept = function(definition)
			intercepts[#intercepts + 1] = definition
		end,
		request = function(options, fn)
			requested = options.url
			network = fn
		end,
		release = function(id)
			released = id
		end,
	},
	ui = {
		image_rewrite = function(_, fn)
			rewrite = fn
		end,
	},
}
dofile(arg[1])
local profile = intercepts[1]
local request = { id = "7", path = "/api/v9/users/42/profile" }
assert(profile.request(request) == "hold")
assert(requested == "https://api.astral.llc/v1/users/42/badges")
network({
	json = {
		badges = {
			{ id = "sponsor", description = "astral Sponsor", icon = "https://api.astral.llc/v1/badges/sponsor.png" },
			{ id = "broken" },
		},
	},
})
assert(released == "7")
local result = profile.response(request, { status = 200, body = "{}" })
assert(#result.body.badges == 2)
assert(result.body.badges[1].id == "astral-sponsor" and result.body.badges[2].id == "discord-badge")
assert(result.body.badges[1].description == "astral Sponsor")
local url = rewrite($"https://cdn.discordapp.com/badge-icons/{result.body.badges[1].icon}.png")
assert(url == "https://api.astral.llc/v1/badges/sponsor.png")
assert(profile.request(request) == nil)
assert(profile.response(request, { status = 404, body = "{}" }) == nil)
local catalog = intercepts[2].response({ path = "/api/v9/users/@me/badges" }, { status = 200, body = "catalog" })
assert(#catalog.body.badges == 2 and catalog.body.badges[2].owned and catalog.body.badges[2].badge_id > 22)
assert(catalog.body.badges[2].description == "CATALOG_DESCRIPTION")
