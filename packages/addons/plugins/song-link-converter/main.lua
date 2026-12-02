local t = astral.i18n.t

local SERVICES = { "spotify", "appleMusic", "youtubeMusic", "deezer", "tidal" }
local LABELS = {
	spotify = "SPOTIFY",
	appleMusic = "APPLE_MUSIC",
	youtubeMusic = "YOUTUBE_MUSIC",
	deezer = "DEEZER",
	tidal = "TIDAL",
}
local SEARCHES = {
	spotify = "https://open.spotify.com/search/%s",
	appleMusic = "https://music.apple.com/search?term=%s",
	youtubeMusic = "https://music.youtube.com/search?q=%s",
	deezer = "https://www.deezer.com/search/%s",
	tidal = "https://tidal.com/search?q=%s",
}
local LOOKUP_TIMEOUT_MS = 4000

local options = {}
for _, service in ipairs(SERVICES) do
	options[#options + 1] = astral.settings.option(service, t(LABELS[service]))
end
astral.settings.choice("service", t("SERVICE"), options, "spotify", { subtitle = t("SERVICE_SUBTITLE") })

local function read_music_link(url)
	local spotify = url:match("^(https://open%.spotify%.com/[%w%-]*/?track/[%w]+)")
		or url:match("^(https://open%.spotify%.com/[%w%-]*/?album/[%w]+)")
		or url:match("^(https://open%.spotify%.com/track/[%w]+)")
		or url:match("^(https://open%.spotify%.com/album/[%w]+)")
	if spotify then
		return { service = "spotify", url = spotify }
	end
	local country, rest = url:match("^https://music%.apple%.com/(%a%a)/[as][lo][bn][ug]m?/[^/?#]+/(%d+[^#]*)")
	if country then
		local album_id = rest:match("^(%d+)")
		local track_id = rest:match("[?&]i=(%d+)")
		return { service = "appleMusic", country = country, id = track_id or album_id }
	end
	local youtube = url:match("^(https://music%.youtube%.com/watch%?v=[%w%-_]+)")
		or url:match("^(https://music%.youtube%.com/playlist%?list=[%w%-_]+)")
	if youtube then
		return { service = "youtubeMusic", url = youtube }
	end
	local kind, id = url:match("^https://w?w?w?%.?deezer%.com/[%a%a/]*(track)/(%d+)")
	if not kind then
		kind, id = url:match("^https://w?w?w?%.?deezer%.com/[%a%a/]*(album)/(%d+)")
	end
	if kind then
		return { service = "deezer", kind = kind, id = id }
	end
	return nil
end

local function url_encode(text)
	return (text:gsub("[^%w%-_%.~]", function(character)
		return string.format("%%%02X", character:byte())
	end))
end

local function unescape(text)
	return (text:gsub("&amp;", "&"):gsub("&#x27;", "'"):gsub("&quot;", '"'))
end

local function meta_content(html, property)
	local value = html:match('<meta[^>]+property="' .. property:gsub("%p", "%%%0") .. '"[^>]+content="([^"]*)"')
	return value and unescape(value) or nil
end

local function joined(artist, title)
	title = title and title:match("^%s*(.-)%s*$")
	if not title or title == "" then
		return nil
	end
	artist = artist and artist:match("^%s*(.-)%s*$")
	return (artist and artist ~= "") and (artist .. " " .. title) or title
end

local function fetch(url, done)
	astral.net.request({ url = url, timeout_ms = LOOKUP_TIMEOUT_MS }, function(response)
		done(response.status == 200 and response or nil)
	end)
end

local function search_query(link, done)
	if link.service == "spotify" then
		fetch(link.url, function(response)
			local html = response and response.body or ""
			local description = meta_content(html, "og:description")
			done(joined(description and description:match("^(.-) · "), meta_content(html, "og:title")))
		end)
	elseif link.service == "appleMusic" then
		local url = string.format("https://itunes.apple.com/lookup?id=%s&country=%s", link.id, link.country)
		fetch(url, function(response)
			local result = response and type(response.json) == "table" and (response.json.results or {})[1] or nil
			done(result and joined(result.artistName, result.trackName or result.collectionName) or nil)
		end)
	elseif link.service == "youtubeMusic" then
		fetch("https://www.youtube.com/oembed?format=json&url=" .. url_encode(link.url), function(response)
			local found = response and type(response.json) == "table" and response.json or nil
			local author = found and type(found.author_name) == "string" and found.author_name:gsub(" %- Topic$", "")
			done(found and joined(author, found.title) or nil)
		end)
	elseif link.service == "deezer" then
		fetch(string.format("https://api.deezer.com/%s/%s", link.kind, link.id), function(response)
			local found = response and type(response.json) == "table" and response.json or nil
			done(found and joined(type(found.artist) == "table" and found.artist.name or nil, found.title) or nil)
		end)
	else
		done(nil)
	end
end

astral.events.on(astral.Event.LinkOpen, function(event)
	local link = type(event.url) == "string" and read_music_link(event.url) or nil
	local target = astral.settings.values.service or "spotify"
	if not link or link.service == target then
		return false
	end
	search_query(link, function(query)
		if query then
			astral.ui.open(string.format(SEARCHES[target], url_encode(query)))
		else
			astral.log("Failed to convert music link " .. event.url .. ": no metadata")
			astral.ui.open(event.url)
		end
	end)
	return true
end)
