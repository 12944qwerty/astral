local handler, handler_types
local resends, requests, changes = 0, {}, {}
local section = { text = function() end, choice = function() end }

astral = {
	Event = { GatewaySend = "gateway.send" },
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
		now_ms = || -> 1700000000000,
		iso = || -> "2023-11-14 23:13",
	},
	json = {
		decode = function(text)
			if text == "external" then
				return { { url = "https://example.com/a.png", external_asset_path = "external/abc" } }
			end
			return { { name = "logo", id = "555" } }
		end,
	},
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = options
			callback({ ok = true, status = 200, body = options.method == "POST" and "external" or "assets" })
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
			assert(event == "gateway.send")
			handler, handler_types = callback, types
		end,
	},
}

dofile(arg[1])

assert(handler_types[1] == "3")
assert(resends == 1)

local spotify = { name = "Spotify", type = 2, application_id = "spotify" }
local presence = handler({ op = 3, data = { status = "online", activities = { spotify } } })
assert(#presence.activities == 1 and presence.activities[1] == spotify)

astral.settings.values = {
	appId = " 123 ",
	appName = "astral",
	type = "streaming",
	streamLink = "https://twitch.tv/astral",
	details = "Porting plugins",
	state = "",
	timestamps = "time",
	largeImage = "https://example.com/a.png",
	largeText = "Big",
	smallImage = "logo",
	buttonOneText = "Site",
	buttonOneUrl = "https://astral.example",
	buttonTwoText = "Half",
}
changes.appName()
assert(#requests == 2)
assert(requests[1].method == "POST" and requests[1].path == "/applications/123/external-assets")
assert(requests[2].path == "/oauth2/applications/123/assets")

presence = handler({ op = 3, data = { status = "idle", activities = { spotify } } })
local activity = presence.activities[2]
assert(presence.status == "idle" and presence.activities[1] == spotify)
assert(activity.application_id == "123" and activity.name == "astral" and activity.type == 1 and activity.flags == 1)
assert(activity.url == "https://twitch.tv/astral" and activity.details == "Porting plugins" and activity.state == nil)
assert(activity.timestamps.start == 1700000000000 - 20000 - 23 * 3600000 - 13 * 60000)
assert(activity.assets.large_image == "mp:external/abc" and activity.assets.large_text == "Big")
assert(activity.assets.small_image == "555" and activity.assets.small_text == nil)
assert(#activity.buttons == 1 and activity.buttons[1] == "Site" and activity.metadata.button_urls[1] == "https://astral.example")

astral.settings.values.type = "playing"
astral.settings.values.timestamps = "now"
presence = handler({ op = 3, data = { activities = {} } })
assert(presence.activities[1].url == nil and presence.activities[1].timestamps.start == 1700000000000)

astral.settings.values.appName = "  "
presence = handler({ op = 3, data = { activities = { spotify } } })
assert(#presence.activities == 1)

local before = resends
astral.on_stop()
assert(resends == before + 1)

print("custom-rpc ok")
