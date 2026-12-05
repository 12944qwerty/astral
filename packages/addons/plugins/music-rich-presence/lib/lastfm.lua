local http = require("lib.http")

local SHARED_API_KEY = "790c37d90400163a5a5fe00d6ca32ef0"

local function site(path)
	return $"https://www.last.fm{path}"
end

local function text_of(field)
	return type(field) == "table" and type(field["#text"]) == "string" and field["#text"] or ""
end

local function large_image(images)
	for _, image in ipairs(type(images) == "table" and images or {}) do
		if image.size == "large" and text_of(image) != "" then
			return text_of(image)
		end
	end
	return nil
end

local function recent_tracks_url(preferences)
	return "https://ws.audioscrobbler.com/2.0/?"
		.. http.query({
			{ "method", "user.getrecenttracks" },
			{ "api_key", preferences.api_key != "" and preferences.api_key or SHARED_API_KEY },
			{ "user", preferences.username },
			{ "limit", "1" },
			{ "format", "json" },
		})
end

local function parse_recent_tracks(response)
	if type(response) != "table" or response.error then
		return nil
	end
	local tracks = response.recenttracks and response.recenttracks.track
	local track = type(tracks) == "table" and (tracks[1] or tracks) or nil
	if type(track) != "table" then
		return nil
	end
	local attributes = track["@attr"]
	if not attributes or not attributes.nowplaying or attributes.nowplaying == "false" then
		return nil
	end
	local artist, album = text_of(track.artist), text_of(track.album)
	return {
		name = track.name != "" and track.name or "Unknown",
		album = album,
		artist = artist != "" and artist or "Unknown",
		track_url = track.url,
		artist_url = artist != "" and site($"/music/{http.encode(artist)}") or nil,
		album_url = site($"/music/{http.encode(artist)}/{http.encode(album)}"),
		image_url = large_image(track.image),
	}
end

return {
	name = "Last.fm",
	id = "lastfm",
	parse_recent_tracks = parse_recent_tracks,
	recent_tracks_url = recent_tracks_url,
	fetch = function(preferences, callback)
		http.json(recent_tracks_url(preferences), nil, function(response)
			callback(parse_recent_tracks(response))
		end)
	end,
	user_url = function(_, username)
		return site($"/user/{http.encode(username)}")
	end,
}
