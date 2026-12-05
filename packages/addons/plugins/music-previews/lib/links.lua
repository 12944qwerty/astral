local SPOTIFY_KINDS = { track = true, album = true, playlist = true }
local APPLE_HOSTS = { ["music.apple.com"] = true, ["itunes.apple.com"] = true, ["geo.music.apple.com"] = true, ["geo.itunes.apple.com"] = true }
local APPLE_KINDS = { album = true, song = true }
local DEEZER_KINDS = { track = true, album = true, playlist = true }

local function spotify(href)
	local path = href:match("^https?://open%.spotify%.com/(.*)")
	if not path then
		return nil
	end
	path = path:gsub("^intl%-[%a%-]+/", "")
	local kind, id = path:match("^(%a+)/(%w+)")
	if not kind or not SPOTIFY_KINDS[kind:lower()] or #id != 22 then
		return nil
	end
	return { service = "spotify", kind = kind:lower(), id = id }
end

local function apple(href)
	local host, country, kind, rest = href:match("^https?://([%w%.]+)/(%a%a)/(%a+)/([^?#]*)")
	if not host or not APPLE_HOSTS[host:lower()] or not APPLE_KINDS[kind:lower()] then
		return nil
	end
	local song = href:match("[?&]i=(%d+)")
	if song then
		return { service = "apple", kind = "song", id = song, country = country:lower() }
	end
	local id = rest:match("id(%d+)/?$") or rest:match("(%d+)/?$")
	return id and { service = "apple", kind = kind:lower(), id = id, country = country:lower() } or nil
end

local function deezer(href)
	local path = href:match("^https?://w?w?w?%.?deezer%.com/(.*)")
	if not path then
		return nil
	end
	path = path:gsub("^%a%a%-%a%a/", ""):gsub("^%a%a/", "")
	local kind, id = path:match("^(%a+)/(%d+)")
	return kind and DEEZER_KINDS[kind:lower()] and { service = "deezer", kind = kind:lower(), id = id } or nil
end

local function tidal(href)
	local id = href:match("^https?://listen%.tidal%.com/browse/track/(%d+)") or href:match("^https?://listen%.tidal%.com/track/(%d+)") or href:match("^https?://tidal%.com/browse/track/(%d+)") or href:match("^https?://tidal%.com/track/(%d+)")
	return id and { service = "tidal", kind = "track", id = id } or nil
end

local function parse(href)
	if type(href) != "string" then
		return nil
	end
	return spotify(href) or apple(href) or deezer(href) or tidal(href)
end

local function in_message(message)
	local found, seen = {}, {}
	local function add(href)
		local link = parse(href)
		if link and not seen[href] then
			seen[href] = true
			link.href = href
			found[#found + 1] = link
		end
	end
	for href in (type(message.content) == "string" and message.content or ""):gmatch("https?://[^%s<>|]+") do
		add(href)
	end
	for _, embed in ipairs(type(message.embeds) == "table" and message.embeds or {}) do
		add(type(embed) == "table" and embed.url or nil)
	end
	return found
end

return { parse = parse, in_message = in_message }
