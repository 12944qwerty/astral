local http = require("lib.http")

local LOOKUP_CACHE_TTL_MS = 15 * 60 * 1000
local MUSICBRAINZ_USER_AGENT = "astral/1.0 (https://github.com/astral-app/astral)"

local cover_art_cache = http.ttl_cache(LOOKUP_CACHE_TTL_MS)
local metadata_cache = http.ttl_cache(LOOKUP_CACHE_TTL_MS)

local function custom_instance(preferences)
	return preferences.backend == "listenbrainz-compatible"
end

local function site_url(preferences, path)
	return (custom_instance(preferences) and preferences.instance_url or "https://listenbrainz.org") .. path
end

local function api_url(preferences, path)
	return (custom_instance(preferences) and preferences.instance_api_url or "https://api.listenbrainz.org") .. path
end

local function youtube_thumbnail(origin_url)
	if type(origin_url) != "string" or not origin_url:find("youtu") then
		return nil
	end
	local id = origin_url:match("[?&]v=([%w_-]+)") or origin_url:match("youtu%.be/([%w_-]+)") or origin_url:match("/embed/([%w_-]+)") or origin_url:match("/live/([%w_-]+)") or origin_url:match("/v/([%w_-]+)")
	return id and $"https://i.ytimg.com/vi/{id}/maxresdefault.jpg" or nil
end

local function lucene_escape(text)
	return (text:gsub("[!()*%-~]", |character| -> "\\" .. character))
end

local function recording_queries(info, track_name, artist_name, release_name)
	local release = release_name != "" and ' AND release:"' .. release_name .. '"' or ""
	local name_query = http.encode(lucene_escape('artist:"' .. artist_name .. '" AND recording:"' .. track_name .. '"' .. release))
	if info and type(info.isrc) == "string" and info.isrc != "" then
		return { http.encode($"isrc:{info.isrc}"), name_query }
	end
	return { name_query }
end

local function parse_playing_now(response)
	local listens = type(response) == "table" and response.payload and response.payload.listens
	local listen = type(listens) == "table" and listens[1]
	if not listen or not listen.playing_now or type(listen.track_metadata) != "table" then
		return nil
	end
	return listen.track_metadata
end

local function cover_from_response(response)
	local images = type(response) == "table" and response.images
	local first = type(images) == "table" and images[1]
	return first and first.thumbnails and first.thumbnails.large or nil
end

local function links_from_ids(preferences, info)
	local album_url = nil
	if info.release_mbid then
		album_url = site_url(preferences, $"/release/{info.release_mbid}")
	elseif info.release_group_mbid then
		album_url = site_url(preferences, $"/release-group/{info.release_group_mbid}")
	end
	local artists = info.artist_mbids
	return {
		track_url = site_url(preferences, $"/track/{info.recording_mbid}"),
		album_url = album_url,
		artist_url = type(artists) == "table" and artists[1] and site_url(preferences, $"/artist/{artists[1]}") or nil,
	}
end

local function pick_release(recording, release_name)
	for _, release in ipairs(recording.releases or {}) do
		if release.title == release_name then
			return release
		end
	end
	return recording.releases and recording.releases[1]
end

local function links_from_recording(preferences, recording, info, release_name)
	local credit = recording["artist-credit"] and recording["artist-credit"][1]
	local artist = credit and credit.artist
	local release = pick_release(recording, release_name)
	local group = release and release["release-group"]
	local album_url = nil
	if release and release.id then
		album_url = site_url(preferences, $"/release/{release.id}/")
	elseif group and group.id then
		album_url = site_url(preferences, $"/release-group/{group.id}/")
	end
	return {
		track_url = site_url(preferences, $"/track/{recording.id}/"),
		album_url = album_url,
		artist_url = artist and artist.id and site_url(preferences, $"/artist/{artist.id}/") or nil,
		album = info and info.release_name or release and release.title or "Unknown",
	}
end

local function cover_art_archive(id, path, callback)
	if cover_art_cache.has(id) then
		callback(cover_art_cache.get(id))
		return
	end
	http.json($"https://coverartarchive.org{path}", nil, function(response)
		local url = cover_from_response(response)
		cover_art_cache.set(id, url)
		callback(url)
	end)
end

local function cover_art(release_id, release_group_id, origin_url, callback)
	local function from_group()
		if not release_group_id then
			callback(youtube_thumbnail(origin_url))
			return
		end
		cover_art_archive(release_group_id, $"/release-group/{release_group_id}", function(url)
			callback(url or youtube_thumbnail(origin_url))
		end)
	end
	if not release_id then
		from_group()
		return
	end
	cover_art_archive(release_id, $"/release/{release_id}", function(url)
		if url then
			callback(url)
		else
			from_group()
		end
	end)
end

local function find_recording(query, callback)
	local url = $"https://musicbrainz.org/ws/2/recording/?fmt=json&limit=1&query={query}"
	http.json(url, { ["user-agent"] = MUSICBRAINZ_USER_AGENT }, function(response)
		local recordings = type(response) == "table" and response.recordings
		callback(type(recordings) == "table" and recordings[1] or nil)
	end)
end

local function merge(into, from)
	for key, value in pairs(from or {}) do
		into[key] = value
	end
	return into
end

local function links(preferences, metadata, callback)
	local info = type(metadata.additional_info) == "table" and metadata.additional_info or nil
	local track_name, artist_name, release_name = metadata.track_name or "", metadata.artist_name or "", metadata.release_name or ""
	if info and info.recording_mbid then
		cover_art(info.release_mbid, info.release_group_mbid, info.origin_url, function(url)
			callback(merge({ image_url = url }, links_from_ids(preferences, info)))
		end)
		return
	end
	local queries = recording_queries(info, track_name, artist_name, release_name)
	local function attempt(index)
		local query = queries[index]
		if not query then
			local fallback = info and info.origin_url and { image_url = youtube_thumbnail(info.origin_url) } or {}
			metadata_cache.set(queries[#queries], fallback)
			callback(fallback)
			return
		end
		if metadata_cache.has(query) then
			callback(metadata_cache.get(query) or {})
			return
		end
		find_recording(query, function(recording)
			if not recording then
				attempt(index + 1)
				return
			end
			local release = pick_release(recording, release_name)
			local group = release and release["release-group"]
			cover_art(release and release.id, group and group.id, info and info.origin_url, function(url)
				local data = merge({ image_url = url }, links_from_recording(preferences, recording, info, release_name))
				metadata_cache.set(query, data)
				callback(data)
			end)
		end)
	end
	attempt(1)
end

return {
	name = "ListenBrainz",
	id = "listenbrainz",
	parse_playing_now = parse_playing_now,
	recording_queries = recording_queries,
	youtube_thumbnail = youtube_thumbnail,
	invalidate = function()
		cover_art_cache.clear()
		metadata_cache.clear()
	end,
	fetch = function(preferences, callback)
		local url = api_url(preferences, $"/1/user/{http.encode(preferences.username)}/playing-now")
		http.json(url, nil, function(response)
			local metadata = parse_playing_now(response)
			if not metadata then
				callback(nil)
				return
			end
			local info = type(metadata.additional_info) == "table" and metadata.additional_info or {}
			links(preferences, metadata, function(found)
				callback(merge({
					name = metadata.track_name != nil and metadata.track_name != "" and metadata.track_name or "Unknown",
					artist = metadata.artist_name or "",
					album = metadata.release_name != nil and metadata.release_name != "" and metadata.release_name or "Unknown",
					service_name = info.music_service_name or info.submission_client,
				}, found))
			end)
		end)
	end,
	user_url = function(preferences, username)
		return site_url(preferences, $"/user/{http.encode(username)}")
	end,
}
