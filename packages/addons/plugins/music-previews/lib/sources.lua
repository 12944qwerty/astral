local TIMEOUT_MS = 15000
local ARTWORK_SIZE = "300x300"
local MP3_HOSTS = { "https://p.scdn.co/", "https://cdnt-preview.dzcdn.net/", "https://cdns-preview-" }

local function text(value)
	return type(value) == "string" and value or ""
end

local function secure(value)
	return text(value):sub(1, 8) == "https://" and value or nil
end

local function child(value, ...)
	local current = value
	for _, key in ipairs({ ... }) do
		if type(current) != "table" then
			return nil
		end
		current = current[key]
	end
	return current
end

local function encode(value)
	return (tostring(value):gsub("[^%w%-%._~]", |character| -> string.format("%%%02X", character:byte())))
end

local function get(url, callback)
	astral.net.request({ url = url, timeout_ms = TIMEOUT_MS }, function(response)
		if not response or response.status != 200 or type(response.body) != "string" then
			callback(nil)
			return
		end
		callback(response.body)
	end)
end

local function get_json(url, callback)
	get(url, function(body)
		local ok, decoded = pcall(astral.json.decode, body or "")
		callback(ok and decoded or nil)
	end)
end

local function with_searches(tracks)
	for _, track in ipairs(tracks) do
		if not track.preview then
			track.search = (track.title .. " " .. track.subtitle):match("^%s*(.-)%s*$")
		end
	end
	return tracks
end

local function clip_type(url)
	for _, host in ipairs(MP3_HOSTS) do
		if url:sub(1, #host) == host then
			return "audio/mpeg"
		end
	end
	return "audio/mp4"
end

local function itunes_items(body)
	local items = {}
	for _, value in ipairs(type(body) == "table" and type(body.results) == "table" and body.results or {}) do
		if type(value) == "table" then
			items[#items + 1] = {
				wrapper = text(value.wrapperType),
				track = text(value.trackName),
				collection = text(value.collectionName),
				artist = text(value.artistName),
				preview = secure(value.previewUrl),
				artwork = secure(value.artworkUrl100),
			}
		end
	end
	return items
end

local function itunes_collection(items)
	local songs, album = {}, nil
	for _, item in ipairs(items) do
		if item.wrapper == "track" and item.track != "" then
			songs[#songs + 1] = { title = item.track, subtitle = item.artist, preview = item.preview }
		elseif item.wrapper == "collection" and not album then
			album = item
		end
	end
	local first = album or items[1]
	if not first or (not album and #songs == 0) then
		return nil
	end
	return { title = album and album.collection or songs[1].title, subtitle = first.artist, cover = first.artwork and first.artwork:gsub("100x100", ARTWORK_SIZE), tracks = songs }
end

local function score(item, words)
	local title, artist = item.track:lower(), item.artist:lower()
	local total = item.preview and 10 or 0
	for _, word in ipairs(words) do
		total += (title:find(word, 1, true) and 100 or 0) + (artist:find(word, 1, true) and 80 or 0)
	end
	return total
end

local function best_preview(items, query)
	local words = {}
	for word in query:lower():gmatch("%S+") do
		words[#words + 1] = word
	end
	local best, best_score = nil, -1
	for _, item in ipairs(items) do
		if item.preview then
			local value = score(item, words)
			if value > best_score then
				best, best_score = item.preview, value
			end
		end
	end
	return best
end

local function search_preview(query, callback)
	get_json($"https://itunes.apple.com/search?term={encode(query)}&media=music&entity=song&limit=10", function(body)
		callback(best_preview(itunes_items(body), query))
	end)
end

local function spotify_entity(html)
	local data = type(html) == "string" and html:match('<script id="__NEXT_DATA__" type="application/json">(.-)</script>')
	local ok, parsed = pcall(astral.json.decode, data or "")
	local entity = ok and child(parsed, "props", "pageProps", "state", "data", "entity")
	return type(entity) == "table" and entity or nil
end

local function spotify_artists(entity)
	if type(entity.artists) != "table" then
		return text(entity.subtitle)
	end
	local names = {}
	for _, artist in ipairs(entity.artists) do
		local name = text(child(artist, "name"))
		if name != "" then
			names[#names + 1] = name
		end
	end
	return table.concat(names, ", ")
end

local function spotify_collection(html)
	local entity = spotify_entity(html)
	if not entity then
		return nil
	end
	local title = text(entity.name) != "" and text(entity.name) or text(entity.title)
	local tracks = {}
	if type(entity.trackList) == "table" then
		for _, entry in ipairs(entity.trackList) do
			local name = text(child(entry, "title"))
			if name != "" then
				tracks[#tracks + 1] = { title = name, subtitle = text(child(entry, "subtitle")):gsub("\u{a0}", " "), preview = secure(child(entry, "audioPreview", "url")) }
			end
		end
	else
		tracks[1] = { title = title, subtitle = spotify_artists(entity), preview = secure(child(entity, "audioPreview", "url")) }
	end
	return { title = title, subtitle = spotify_artists(entity), tracks = with_searches(tracks) }
end

local function deezer_collection(body)
	if type(body) != "table" or body.error or text(body.title) == "" then
		return nil
	end
	local listed = type(child(body, "tracks", "data")) == "table" and body.tracks.data or { body }
	local tracks = {}
	for _, value in ipairs(listed) do
		if type(value) == "table" and text(value.title) != "" then
			tracks[#tracks + 1] = { title = value.title, subtitle = text(child(value, "artist", "name")), preview = secure(value.preview) }
		end
	end
	return { title = body.title, subtitle = text(child(body, "artist", "name")) != "" and body.artist.name or text(child(body, "creator", "name")), tracks = with_searches(tracks) }
end

local function html_entities(value)
	return (value:gsub("&quot;", '"'):gsub("&#39;", "'"):gsub("&lt;", "<"):gsub("&gt;", ">"):gsub("&amp;", "&"))
end

local function tidal_collection(html)
	local heading = type(html) == "string" and html:match('<meta property="og:title" content="([^"]*)"')
	if not heading then
		return nil
	end
	heading = html_entities(heading)
	local artist, title = heading:match("^(.-) %- (.+)$")
	if not artist or artist == "" or heading:sub(-5) == "TIDAL" then
		return nil
	end
	return { title = title, subtitle = artist, tracks = with_searches({ { title = title, subtitle = artist } }) }
end

local LOADERS = {
	apple = function(link, callback)
		get_json($"https://itunes.apple.com/lookup?id={link.id}&entity=song&country={link.country}", function(body)
			callback(itunes_collection(itunes_items(body)))
		end)
	end,
	deezer = function(link, callback)
		get_json($"https://api.deezer.com/{link.kind}/{link.id}", function(body)
			callback(deezer_collection(body))
		end)
	end,
	tidal = function(link, callback)
		get($"https://tidal.com/browse/track/{link.id}", function(html)
			callback(tidal_collection(html))
		end)
	end,
	spotify = function(link, callback)
		get($"https://open.spotify.com/embed/{link.kind}/{link.id}", function(html)
			callback(spotify_collection(html))
		end)
	end,
}

local function pick_clip(collection, callback)
	for _, track in ipairs(collection.tracks) do
		if track.preview then
			callback({ url = track.preview, title = track.title, content_type = clip_type(track.preview) })
			return
		end
	end
	for _, track in ipairs(collection.tracks) do
		if track.search then
			search_preview(track.search, function(url)
				callback(url and { url = url, title = track.title, content_type = clip_type(url) } or nil)
			end)
			return
		end
	end
	callback(nil)
end

local function load_clip(link, callback)
	LOADERS[link.service](link, function(collection)
		if not collection then
			callback(nil)
			return
		end
		pick_clip(collection, callback)
	end)
end

return {
	load_clip = load_clip,
	clip_type = clip_type,
	best_preview = best_preview,
	spotify_collection = spotify_collection,
	deezer_collection = deezer_collection,
	tidal_collection = tidal_collection,
	itunes_collection = itunes_collection,
	itunes_items = itunes_items,
}
