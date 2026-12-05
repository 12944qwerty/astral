local DISCORD_APP_ID = "1108588077900898414"
local LASTFM_PLACEHOLDER_IMAGE_HASH = "2a96cbd8b46e442fc41c2b86b821562f"
local PLAYING, LISTENING, CUSTOM_STATUS = 0, 2, 4
local INSTANCE = 1
local STATUS_DISPLAY = { off = 0, artist = 1, track = 2 }

local function fill_status_name(template, track)
	return (template:gsub("{artist}", |_| -> track.artist or ""):gsub("{album}", |_| -> track.album or ""):gsub("{title}", |_| -> track.name or ""))
end

local function format_status_name(preferences, track)
	local custom = || -> fill_status_name(preferences.status_name, track)
	local format = preferences.name_format
	if format == "artist-first" then
		return $"{track.artist} - {track.name}"
	elseif format == "song-first" then
		return $"{track.name} - {track.artist}"
	elseif format == "artist" then
		return track.artist
	elseif format == "song" then
		return track.name
	elseif format == "album" then
		return track.album != nil and track.album != "" and track.album or custom()
	elseif format == "service-name" then
		return track.service_name or custom()
	end
	return custom()
end

local function pick_large_image(preferences, track)
	local image = track.image_url
	if preferences.show_album_cover and type(image) == "string" and image != "" and not image:find(LASTFM_PLACEHOLDER_IMAGE_HASH, 1, true) then
		return image
	end
	return preferences.missing_art == "placeholder" and "placeholder" or nil
end

local function should_hide(preferences, activities)
	for _, activity in ipairs(activities or {}) do
		if type(activity) == "table" and tostring(activity.application_id) != DISCORD_APP_ID then
			if preferences.hide_with_activity and activity.type != CUSTOM_STATUS then
				return true
			end
			if preferences.hide_with_spotify and activity.type == LISTENING then
				return true
			end
		end
	end
	return false
end

local function asset_keys(preferences, track, scrobbler)
	local large = pick_large_image(preferences, track)
	if not large then
		return { large = $"{scrobbler.id}-large" }
	end
	return { large = large, small = preferences.show_logo and $"{scrobbler.id}-small" or nil }
end

local function build(preferences, track, scrobbler, resolved)
	local keys = asset_keys(preferences, track, scrobbler)
	local album = track.album != nil and track.album != "" and track.album or nil
	local assets = { large_image = resolved(keys.large), large_text = album }
	if keys.small then
		assets.small_image = resolved(keys.small)
		assets.small_text = scrobbler.id
	end
	local activity = {
		application_id = DISCORD_APP_ID,
		name = format_status_name(preferences, track),
		details = track.name,
		state = track.artist,
		status_display_type = STATUS_DISPLAY[preferences.status_display] or 1,
		assets = assets,
		type = preferences.listening and LISTENING or PLAYING,
		flags = INSTANCE,
	}
	if preferences.share_username and preferences.username != "" then
		activity.buttons = { $"{scrobbler.name} Profile" }
		activity.metadata = { button_urls = { scrobbler.user_url(preferences, preferences.username) } }
	end
	if preferences.clickable_links then
		activity.details_url = track.track_url
		activity.state_url = track.artist_url
		if album then
			assets.large_url = track.album_url
		end
	end
	return activity
end

return {
	DISCORD_APP_ID = DISCORD_APP_ID,
	fill_status_name = fill_status_name,
	format_status_name = format_status_name,
	pick_large_image = pick_large_image,
	should_hide = should_hide,
	asset_keys = asset_keys,
	build = build,
}
