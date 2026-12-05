local activity_lib = require("lib.activity")
local lastfm = require("lib.lastfm")
local listenbrainz = require("lib.listenbrainz")
local t = astral.i18n.t

local POLL_INTERVAL_MS = 16000
local SETTINGS_REFRESH_MS = 750
local LASTFM_API_KEY_URL = "https://www.last.fm/api/account/create"

local scrobbler_section = astral.settings.section(t("SCROBBLER"))
scrobbler_section:choice("scrobblerBackend", t("SCROBBLER"), {
	astral.settings.option("lastfm", t("SCROBBLER_LASTFM")),
	astral.settings.option("listenbrainz", t("SCROBBLER_LISTENBRAINZ")),
	astral.settings.option("listenbrainz-compatible", t("SCROBBLER_LISTENBRAINZ_COMPATIBLE")),
}, "lastfm")
scrobbler_section:text("username", t("USERNAME"), "", t("USERNAME_SUBTITLE"))
scrobbler_section:text("apiKey", t("API_KEY"), "", t("API_KEY_SUBTITLE"))
scrobbler_section:button("createApiKey", t("CREATE_API_KEY"), function()
	astral.ui.open(LASTFM_API_KEY_URL)
end, { subtitle = t("CREATE_API_KEY_SUBTITLE") })
scrobbler_section:text("instanceBaseURL", t("INSTANCE_URL"), "", t("INSTANCE_SUBTITLE"))
scrobbler_section:text("instanceAPIBaseUrl", t("API_URL"), "", t("INSTANCE_SUBTITLE"))

local activity_section = astral.settings.section(t("ACTIVITY"))
activity_section:text("statusName", t("STATUS_NAME"), "some music", t("STATUS_NAME_SUBTITLE"))
activity_section:choice("nameFormat", t("NAME_FORMAT"), {
	astral.settings.option("status-name", t("NAME_FORMAT_STATUS_NAME")),
	astral.settings.option("service-name", t("NAME_FORMAT_SERVICE_NAME")),
	astral.settings.option("artist-first", t("NAME_FORMAT_ARTIST_FIRST")),
	astral.settings.option("song-first", t("NAME_FORMAT_SONG_FIRST")),
	astral.settings.option("artist", t("NAME_FORMAT_ARTIST")),
	astral.settings.option("song", t("NAME_FORMAT_SONG")),
	astral.settings.option("album", t("NAME_FORMAT_ALBUM")),
}, "status-name")
activity_section:choice("statusDisplayType", t("MEMBER_LIST_SHOWS"), {
	astral.settings.option("off", t("MEMBER_LIST_ACTIVITY")),
	astral.settings.option("artist", t("MEMBER_LIST_ARTIST")),
	astral.settings.option("track", t("MEMBER_LIST_TRACK")),
}, "artist")
activity_section:choice("missingArt", t("WITHOUT_ALBUM_ART"), {
	astral.settings.option("logo", t("MISSING_ART_LOGO")),
	astral.settings.option("placeholder", t("MISSING_ART_PLACEHOLDER")),
}, "logo")
activity_section:switch("useListeningStatus", t("LISTENING_STATUS"), false, { subtitle = t("LISTENING_STATUS_SUBTITLE") })
activity_section:switch("clickableLinks", t("CLICKABLE_LINKS"), true, { subtitle = t("CLICKABLE_LINKS_SUBTITLE") })
activity_section:switch("shareUsername", t("PROFILE_BUTTON"), false, { subtitle = t("PROFILE_BUTTON_SUBTITLE") })
activity_section:switch("showAlbumCover", t("ALBUM_COVER"), true, { subtitle = t("ALBUM_COVER_SUBTITLE") })
activity_section:switch("showLogo", t("SCROBBLER_LOGO"), true, { subtitle = t("SCROBBLER_LOGO_SUBTITLE") })

local hiding_section = astral.settings.section(t("HIDING"))
hiding_section:switch("hideWithSpotify", t("HIDE_WITH_SPOTIFY"), true, { subtitle = t("HIDE_WITH_SPOTIFY_SUBTITLE") })
hiding_section:switch("hideWithActivity", t("HIDE_WITH_ACTIVITY"), false, { subtitle = t("HIDE_WITH_ACTIVITY_SUBTITLE") })

local SETTING_KEYS = {
	"scrobblerBackend",
	"username",
	"apiKey",
	"instanceBaseURL",
	"instanceAPIBaseUrl",
	"statusName",
	"nameFormat",
	"statusDisplayType",
	"missingArt",
	"useListeningStatus",
	"clickableLinks",
	"shareUsername",
	"showAlbumCover",
	"showLogo",
	"hideWithSpotify",
	"hideWithActivity",
}

local function trimmed(key)
	local value = astral.settings.values[key]
	return type(value) == "string" and value:match("^%s*(.-)%s*$") or ""
end

local function base_url(key)
	return (trimmed(key):gsub("/+$", ""))
end

local function flag(key, default)
	local value = astral.settings.values[key]
	if value == nil then
		return default
	end
	return value == true
end

local function read_preferences()
	return {
		backend = astral.settings.values.scrobblerBackend or "lastfm",
		username = trimmed("username"),
		api_key = trimmed("apiKey"),
		instance_url = base_url("instanceBaseURL"),
		instance_api_url = base_url("instanceAPIBaseUrl"),
		status_name = trimmed("statusName") != "" and trimmed("statusName") or "some music",
		name_format = astral.settings.values.nameFormat or "status-name",
		status_display = astral.settings.values.statusDisplayType or "artist",
		missing_art = astral.settings.values.missingArt or "logo",
		listening = flag("useListeningStatus", false),
		clickable_links = flag("clickableLinks", true),
		share_username = flag("shareUsername", false),
		show_album_cover = flag("showAlbumCover", true),
		show_logo = flag("showLogo", true),
		hide_with_spotify = flag("hideWithSpotify", true),
		hide_with_activity = flag("hideWithActivity", false),
	}
end

local function can_query(preferences)
	if preferences.username == "" then
		return false
	end
	return preferences.backend != "listenbrainz-compatible" or (preferences.instance_url != "" and preferences.instance_api_url != "")
end

local resolved = {}
local resolving = {}
local session_activities = {}
local current = nil
local last_sent = "null"
local running = false
local stale = false
local refresh_timer = nil

local function publish(activity)
	local serialized = activity and astral.json.encode(activity) or "null"
	if serialized == last_sent then
		return
	end
	last_sent = serialized
	current = activity
	astral.gateway.resend_presence()
end

local function decode(body)
	local ok, decoded = pcall(astral.json.decode, body or "")
	return ok and decoded or nil
end

local function resolve_url(image, callback)
	astral.discord.request({
		method = "POST",
		path = $"/applications/{activity_lib.DISCORD_APP_ID}/external-assets",
		body = { urls = { image } },
	}, function(response)
		local list = response.ok and decode(response.body)
		local path = type(list) == "table" and list[1] and list[1].external_asset_path
		callback(type(path) == "string" and $"mp:{path}" or nil)
	end)
end

local function resolve_key(key, callback)
	astral.discord.request({ path = $"/oauth2/applications/{activity_lib.DISCORD_APP_ID}/assets" }, function(response)
		local list = response.ok and decode(response.body)
		for _, asset in ipairs(type(list) == "table" and list or {}) do
			resolved[asset.name] = asset.id
		end
		callback(resolved[key])
	end)
end

local function resolve_all(keys, done)
	local pending = 0
	local function finish()
		pending -= 1
		if pending == 0 then
			done()
		end
	end
	pending += 1
	for _, key in pairs(keys) do
		if key and resolved[key] == nil and not resolving[key] then
			resolving[key] = true
			pending += 1
			local resolver = key:match("^https?://") and resolve_url or resolve_key
			resolver(key, function(id)
				resolving[key] = nil
				resolved[key] = id or false
				finish()
			end)
		end
	end
	finish()
end

local function scrobbler_for(preferences)
	return preferences.backend == "lastfm" and lastfm or listenbrainz
end

local function query(callback)
	local preferences = read_preferences()
	if not can_query(preferences) or activity_lib.should_hide(preferences, session_activities) then
		callback(nil)
		return
	end
	local scrobbler = scrobbler_for(preferences)
	scrobbler.fetch(preferences, function(track)
		if not track then
			callback(nil)
			return
		end
		resolve_all(activity_lib.asset_keys(preferences, track, scrobbler), function()
			callback(activity_lib.build(preferences, track, scrobbler, |key| -> key and resolved[key] or nil))
		end)
	end)
end

local function run()
	running = true
	stale = false
	query(function(activity)
		running = false
		if stale then
			run()
			return
		end
		publish(activity)
	end)
end

local function poll()
	if not running then
		run()
	end
end

local function refresh()
	if refresh_timer then
		astral.time.cancel(refresh_timer)
	end
	refresh_timer = astral.time.after(SETTINGS_REFRESH_MS, function()
		refresh_timer = nil
		if running then
			stale = true
		else
			run()
		end
	end)
end

local function others(activities)
	local found = {}
	for _, activity in ipairs(type(activities) == "table" and activities or {}) do
		if type(activity) == "table" and tostring(activity.application_id) != activity_lib.DISCORD_APP_ID then
			found[#found + 1] = activity
		end
	end
	return found
end

astral.events.on(astral.Event.GatewaySend, function(frame)
	local presence = frame.data
	if type(presence) != "table" then
		return nil
	end
	local activities = others(presence.activities)
	if current and not activity_lib.should_hide(read_preferences(), activities) then
		activities[#activities + 1] = current
	end
	presence.activities = activities
	return presence
end, { "3" })

astral.events.on(astral.Event.Gateway, function(event)
	local found = {}
	for _session_index, session in ipairs(type(event.data) == "table" and event.data or {}) do
		for _activity_index, activity in ipairs(others(session.activities)) do
			found[#found + 1] = activity
		end
	end
	session_activities = found
end, { "SESSIONS_REPLACE" })

for _, key in ipairs(SETTING_KEYS) do
	astral.settings.on_change(key, function()
		if key:sub(1, 8) == "instance" then
			listenbrainz.invalidate()
		end
		refresh()
	end)
end

astral.time.every(POLL_INTERVAL_MS, poll)

astral.on_stop = function()
	if current then
		current = nil
		astral.gateway.resend_presence()
	end
end

poll()
