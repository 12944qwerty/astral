package.path = arg[1]:gsub("main.lua$", "?.lua;") .. package.path

local send_handler, gateway_handler, poll_callback, opened
local resends, timers, changes, requests, net_urls = 0, {}, {}, {}, {}
local responses = {}
local section = { text = function() end, choice = function() end, switch = function() end, button = function(_, _, _, callback) opened = callback end }

local json_values = {}
local function stash(value)
	json_values[#json_values + 1] = value
	return $"json:{#json_values}"
end

astral = {
	Event = { GatewaySend = "gateway.send", Gateway = "gateway" },
	i18n = { t = |key| -> key },
	settings = {
		values = {},
		section = || -> section,
		option = |value, title| -> { value = value, title = title },
		on_change = function(key, callback)
			changes[key] = callback
		end,
	},
	time = {
		now_ms = || -> 1000,
		every = function(_, callback)
			poll_callback = callback
		end,
		after = function(_, callback)
			timers[#timers + 1] = callback
			return #timers
		end,
		cancel = function() end,
	},
	json = {
		encode = function(value)
			local function encode(item)
				if type(item) != "table" then
					return tostring(item)
				end
				local parts = {}
				for key, inner in pairs(item) do
					parts[#parts + 1] = tostring(key) .. "=" .. encode(inner)
				end
				table.sort(parts)
				return "{" .. table.concat(parts, ",") .. "}"
			end
			return encode(value)
		end,
		decode = function(text)
			return json_values[tonumber(text:match("^json:(%d+)$"))]
		end,
	},
	net = {
		request = function(options, callback)
			net_urls[#net_urls + 1] = options.url
			for pattern, value in pairs(responses) do
				if options.url:find(pattern, 1, true) then
					callback({ status = 200, body = stash(value) })
					return
				end
			end
			callback({ status = 404, body = "" })
		end,
	},
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = options
			if options.method == "POST" then
				callback({ ok = true, status = 200, body = stash({ { external_asset_path = "external/cover" } }) })
			else
				callback({ ok = true, status = 200, body = stash({ { name = "lastfm-small", id = "11" }, { name = "lastfm-large", id = "22" }, { name = "placeholder", id = "33" } }) })
			end
		end,
	},
	gateway = {
		resend_presence = function()
			resends += 1
			return true
		end,
	},
	events = {
		on = function(event, callback, types)
			if event == "gateway.send" then
				assert(types[1] == "3")
				send_handler = callback
			else
				assert(types[1] == "SESSIONS_REPLACE")
				gateway_handler = callback
			end
		end,
	},
	ui = {
		open = function(url)
			opened = url
		end,
	},
}

dofile(arg[1])

local lastfm = require("lib.lastfm")
local listenbrainz = require("lib.listenbrainz")
local activity = require("lib.activity")

assert(resends == 0 and #net_urls == 0)

local function presence(activities)
	return send_handler({ op = 3, data = { status = "online", activities = activities } })
end

local custom_status = { name = "Custom Status", type = 4 }
assert(#presence({ custom_status }).activities == 1)

responses["ws.audioscrobbler.com"] = {
	recenttracks = {
		track = {
			{
				name = "Song",
				url = "https://www.last.fm/music/Artist/_/Song",
				artist = { ["#text"] = "Artist" },
				album = { ["#text"] = "Album" },
				image = { { size = "large", ["#text"] = "https://lastfm.freetls.fastly.net/cover.png" } },
				["@attr"] = { nowplaying = "true" },
			},
		},
	},
}
astral.settings.values = { username = " me ", shareUsername = true }
poll_callback()
assert(net_urls[1]:find("user=me", 1, true) and net_urls[1]:find("api_key=790c", 1, true))
assert(resends == 1)

local shown = presence({ custom_status })
local mine = shown.activities[2]
assert(shown.activities[1] == custom_status)
assert(mine.application_id == activity.DISCORD_APP_ID and mine.name == "some music" and mine.type == 0 and mine.flags == 1)
assert(mine.details == "Song" and mine.state == "Artist" and mine.status_display_type == 1)
assert(mine.assets.large_image == "mp:external/cover" and mine.assets.large_text == "Album")
assert(mine.assets.small_image == "11" and mine.assets.small_text == "lastfm")
assert(mine.assets.large_url == "https://www.last.fm/music/Artist/Album")
assert(mine.details_url == "https://www.last.fm/music/Artist/_/Song" and mine.state_url == "https://www.last.fm/music/Artist")
assert(mine.buttons[1] == "Last.fm Profile" and mine.metadata.button_urls[1] == "https://www.last.fm/user/me")

poll_callback()
assert(resends == 1)

local spotify = { name = "Spotify", type = 2, application_id = "spotify" }
assert(#presence({ spotify }).activities == 1)

gateway_handler({ type = "SESSIONS_REPLACE", data = { { activities = { spotify } } } })
poll_callback()
assert(resends == 2 and #presence({}).activities == 0)
gateway_handler({ type = "SESSIONS_REPLACE", data = { { activities = {} } } })

astral.settings.values.nameFormat = "artist-first"
astral.settings.values.useListeningStatus = true
astral.settings.values.showAlbumCover = false
astral.settings.values.missingArt = "placeholder"
changes.nameFormat()
timers[#timers]()
mine = presence({}).activities[1]
assert(mine.name == "Artist - Song" and mine.type == 2 and mine.assets.large_image == "33")

astral.settings.values.missingArt = "logo"
changes.missingArt()
timers[#timers]()
mine = presence({}).activities[1]
assert(mine.assets.large_image == "22" and mine.assets.small_image == nil)

assert(activity.fill_status_name("{title} by {artist} on {album}", { name = "S", artist = "A", album = "B" }) == "S by A on B")
assert(activity.format_status_name({ name_format = "album", status_name = "x" }, { album = "" }) == "x")
assert(activity.should_hide({ hide_with_activity = true }, { { type = 0, application_id = "1" } }))
assert(not activity.should_hide({ hide_with_activity = true }, { { type = 4 } }))
assert(not activity.pick_large_image({ show_album_cover = true, missing_art = "logo" }, { image_url = "https://x/2a96cbd8b46e442fc41c2b86b821562f.png" }))

assert(lastfm.parse_recent_tracks({ recenttracks = { track = { name = "x", ["@attr"] = {} } } }) == nil)
assert(lastfm.parse_recent_tracks({ error = 6 }) == nil)

assert(listenbrainz.parse_playing_now({ payload = { listens = { { playing_now = true, track_metadata = { track_name = "T" } } } } }).track_name == "T")
assert(listenbrainz.parse_playing_now({ payload = { listens = {} } }) == nil)
assert(listenbrainz.youtube_thumbnail("https://www.youtube.com/watch?v=abc_D-1") == "https://i.ytimg.com/vi/abc_D-1/maxresdefault.jpg")
assert(listenbrainz.youtube_thumbnail("https://youtu.be/xyz") == "https://i.ytimg.com/vi/xyz/maxresdefault.jpg")
assert(listenbrainz.youtube_thumbnail("https://example.com/watch?v=abc") == nil)
local queries = listenbrainz.recording_queries({ isrc = "USX1" }, "T", "A", "")
assert(#queries == 2 and queries[1] == "isrc%3AUSX1")

responses = {}
responses["api.listenbrainz.org/1/user/me/playing-now"] = {
	payload = {
		listens = {
			{
				playing_now = true,
				track_metadata = {
					track_name = "LB Song",
					artist_name = "LB Artist",
					release_name = "LB Album",
					additional_info = { recording_mbid = "rec", release_mbid = "rel", artist_mbids = { "art" }, music_service_name = "spotify.com" },
				},
			},
		},
	},
}
responses["coverartarchive.org/release/rel"] = { images = { { thumbnails = { large = "https://coverartarchive.org/large.jpg" } } } }
astral.settings.values = { username = "me", scrobblerBackend = "listenbrainz", nameFormat = "service-name" }
changes.scrobblerBackend()
timers[#timers]()
mine = presence({}).activities[1]
assert(mine.name == "spotify.com" and mine.details == "LB Song" and mine.state == "LB Artist")
assert(mine.details_url == "https://listenbrainz.org/track/rec" and mine.state_url == "https://listenbrainz.org/artist/art")
assert(mine.assets.large_url == "https://listenbrainz.org/release/rel" and mine.assets.large_image == "mp:external/cover")

astral.settings.values = { username = "me", scrobblerBackend = "listenbrainz-compatible", instanceBaseURL = "https://lb.example/" }
changes.instanceBaseURL()
timers[#timers]()
assert(#presence({}).activities == 0)

responses = {}
astral.settings.values = { username = "me" }
changes.username()
timers[#timers]()
assert(#presence({}).activities == 0)

opened = nil
section.button = nil
astral.ui.open("https://www.last.fm/api/account/create")
assert(opened == "https://www.last.fm/api/account/create")

local before = resends
astral.on_stop()
assert(resends == before)

print("music-rich-presence ok")
