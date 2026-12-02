local t = astral.i18n.t
local CDN = "https://cdn.discordapp.com/"
local MEDIA = "https://media.discordapp.net/"
local COLLECTIBLES = CDN .. "media/v1/collectibles-shop/"
local TEXT_AND_IMAGES = 6
local GIF_AUTO_PLAY = { TEXT_AND_IMAGES, 11, 1 }
local ANIMATE_EMOJI = { TEXT_AND_IMAGES, 14, 1 }
local ANIMATE_STICKERS = { TEXT_AND_IMAGES, 15, 1 }
local ALWAYS_ANIMATE_STICKERS = 0

local TOGGLES = {
	{ key = "avatars", title = "AVATARS" },
	{ key = "decorations", title = "DECORATIONS" },
	{ key = "nameplates", title = "NAMEPLATES" },
	{ key = "profileEffects", title = "PROFILE_EFFECTS" },
	{ key = "servers", title = "SERVER_ICONS" },
	{ key = "emojis", title = "EMOJIS" },
	{ key = "stickers", title = "STICKERS" },
	{ key = "gifs", title = "GIFS" },
}

for _, toggle in ipairs(TOGGLES) do
	astral.settings.switch(toggle.key, t(toggle.title), true, { subtitle = t(toggle.title .. "_SUBTITLE") })
end

local function enabled(key)
	return astral.settings.values[key] ~= false
end

local function with_query(url, key, value)
	local base, query = url:match("^([^?]*)%??(.*)$")
	local pattern = "([?&]?)" .. key .. "=[^&]*"
	if query:find("^" .. key .. "=") or query:find("&" .. key .. "=") then
		local updated = query:gsub(pattern, "%1" .. key .. "=" .. value)
		return updated ~= query and (base .. "?" .. updated) or nil
	end
	return base .. "?" .. (query == "" and "" or query .. "&") .. key .. "=" .. value
end

local function with_animated(url)
	return with_query(url, "animated", "true")
end

local animated_emoji = {}

local function emoji_is_animated(url)
	local id = url:match("/emojis/(%d+)")
	if not id then
		return false
	end
	if animated_emoji[id] == nil then
		local emoji = astral.discord.emoji(id)
		if not emoji then
			return false
		end
		animated_emoji[id] = emoji.animated == true
	end
	return animated_emoji[id]
end

local function animated_hash(url)
	return url:match("/(a_%x+)%.%a+") ~= nil
end

local function banner_owner_is_server(url)
	local id = url:match("/banners/(%d+)/")
	return id ~= nil and astral.discord.guild(id) ~= nil
end

local function rewrite_hashed(key)
	return function(url)
		if not enabled(key) or not animated_hash(url) then
			return nil
		end
		return with_animated(url)
	end
end

local function rewrite_banner(url)
	local key = banner_owner_is_server(url) and "servers" or "avatars"
	return rewrite_hashed(key)(url)
end

local function rewrite_emoji(url)
	if not enabled("emojis") or not emoji_is_animated(url) then
		return nil
	end
	return with_animated(url)
end

local function rewrite_passthrough(key)
	return function(url)
		if not enabled(key) then
			return nil
		end
		return with_query(url, "passthrough", "true")
	end
end

local function rewrite_animated_sticker(url)
	if not url:find("passthrough=false", 1, true) then
		return nil
	end
	return rewrite_passthrough("stickers")(url)
end

local function rewrite_decoration(url)
	if not url:match("/avatar%-decoration%-presets/a_") then
		return nil
	end
	return rewrite_passthrough("decorations")(url)
end

local function rewrite_collectible(url)
	if not enabled("nameplates") then
		return nil
	end
	local base = url:match("^(" .. COLLECTIBLES:gsub("%p", "%%%0") .. "%d+)/static$")
	return base and (base .. "/animated?animated=true") or nil
end

local function rewrite_profile_effect(url)
	if not enabled("profileEffects") then
		return nil
	end
	local base = url:match("^(.-/profile_effects/.-)/static(%.%a+)$")
	return base and url:gsub("/static(%.%a+)$", "/animated%1") or nil
end

local REWRITES = {
	["avatars/"] = rewrite_hashed("avatars"),
	["guilds/"] = rewrite_hashed("avatars"),
	["banners/"] = rewrite_banner,
	["icons/"] = rewrite_hashed("servers"),
	["role-icons/"] = rewrite_hashed("servers"),
	["emojis/"] = rewrite_emoji,
	["stickers/"] = rewrite_animated_sticker,
	["avatar-decoration-presets/"] = rewrite_decoration,
	["assets/profile_effects/"] = rewrite_profile_effect,
}

local function rewrite_any(host)
	return function(url)
		if url:sub(1, #COLLECTIBLES) == COLLECTIBLES then
			return rewrite_collectible(url)
		end
		local path = url:sub(#host + 1)
		for prefix, rewrite in pairs(REWRITES) do
			if path:sub(1, #prefix) == prefix then
				return rewrite(url)
			end
		end
		return nil
	end
end

astral.ui.image_rewrite(CDN, rewrite_any(CDN))
astral.ui.image_rewrite(MEDIA, rewrite_any(MEDIA))

local OVERRIDES = {
	{ key = "emojis", path = ANIMATE_EMOJI, value = true },
	{ key = "stickers", path = ANIMATE_STICKERS, value = ALWAYS_ANIMATE_STICKERS },
	{ key = "gifs", path = GIF_AUTO_PLAY, value = true },
}

local function sync_overrides()
	for _, entry in ipairs(OVERRIDES) do
		if enabled(entry.key) then
			astral.discord.override_setting(entry.path, entry.value)
		else
			astral.discord.clear_setting(entry.path)
		end
	end
end

sync_overrides()
for _, toggle in ipairs(TOGGLES) do
	astral.settings.on_change(toggle.key, function()
		sync_overrides()
		astral.ui.refresh()
	end)
end
