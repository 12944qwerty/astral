local values, stored, rates, inserts, intercepts = {}, {}, {}, {}, {}
local gateway, refreshes, changes = nil, 0, {}
local toasts, shares, streams, playback, requests = {}, {}, {}, nil, {}

local section = {}
function section.choice(_, key, _, _, default)
	values[key] = default
end
function section.switch(_, key, _, default)
	values[key] = default
end

astral = {
	i18n = {
		t = |key, fields| -> fields and ($"{key}:{fields.speed}") or key,
	},
	settings = {
		values = values,
		section = || -> section,
		option = |value, title| -> { value = value, title = title },
		set = function(key, value)
			values[key] = value
		end,
		on_change = function(key, fn)
			changes[key] = fn
		end,
	},
	storage = {
		get = |key| -> stored[key],
		set = function(key, value)
			stored[key] = value
		end,
	},
	media = {
		set_audio_rate = function(rate)
			rates[#rates + 1] = rate
			return true
		end,
	},
	ui = {
		insert = function(selector, build, press)
			inserts[selector.id] = { build = build, press = press }
		end,
		refresh = function()
			refreshes += 1
		end,
		toast = function(text)
			toasts[#toasts + 1] = text
		end,
		share_file = function(url, name, callback)
			shares[#shares + 1] = { url = url, name = name }
			callback(false)
		end,
	},
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = options.path
			callback({
				ok = true,
				body = {
					{ id = "702", channel_id = "7", flags = 8192, attachments = { { id = "701", url = "https://cdn.discordapp.com/attachments/7/701/v.ogg" } } },
					{ id = "900", channel_id = "7", flags = 8192, attachments = { { id = "901", url = "https://cdn.discordapp.com/attachments/7/901/v.ogg" } } },
					{ id = "800", channel_id = "7", flags = 0, attachments = {} },
				},
			})
		end,
		raw_message = |channel, message| -> channel == "1" and message == "9" and {
			attachments = { { url = "https://cdn.discordapp.com/a/voice-message.ogg", filename = "voice-message.ogg" } },
		} or nil,
	},
	net = {
		intercept = function(spec)
			intercepts[spec.method] = spec
		end,
	},
	json = {
		decode = |value| -> value,
		encode = |value| -> value,
	},
	events = {
		on = function(event, fn)
			if event == "audio.playback" then
				playback = fn
			else
				gateway = fn
			end
		end,
	},
	audio = {
		stream = function(url, options)
			streams[#streams + 1] = { url = url, id = options.id }
			return true
		end,
	},
	list = {
		find = function(list, test)
			for _, item in ipairs(list) do
				if test(item) then
					return item
				end
			end
		end,
	},
	Event = { Gateway = "gateway", AudioPlayback = "audio.playback" },
	InsertNodeType = { View = "view", Text = "text" },
	Align = { Center = "center" },
	Justify = { Center = "center" },
}
dofile(arg[1])

local play = inserts.Play
assert(play and inserts.Pause)
assert(rates[1] == 1)
rates = {}
local pill = play.build({ channel_id = "1" })[1]
assert(pill.children[1].text == "1×" and rates[1] == 1)
play.press({ channel_id = "1" }, "speed")
assert(values.speed == "1.5" and rates[2] == 1.5 and refreshes == 1)
assert(play.build({ channel_id = "1" })[1].children[1].text == "1.5×")
local controls = play.build({ channel_id = "1", message_id = "9" })
assert(#controls == 2 and controls[2].action == "download")
play.press({ channel_id = "1", message_id = "9" }, "download")
assert(shares[1].url == "https://cdn.discordapp.com/a/voice-message.ogg" and shares[1].name == "voice-message.ogg")
assert(toasts[1]:find("^DOWNLOADING") and toasts[2] == "DOWNLOAD_FAILED")
play.press({ channel_id = "1", message_id = "8" }, "download")
assert(#shares == 1 and toasts[3] == "DOWNLOAD_FAILED")

values.perChat = true
play.press({ channel_id = "2" }, "speed")
assert(values.speed == "1.5" and stored.chatSpeeds["2"] == "2.0" and rates[#rates] == 2)
assert(play.build({ channel_id = "1" })[1].children[1].text == "1.5×" and rates[#rates] == 1.5)

local send = intercepts.POST.request
local voice = send({ body = { content = "", attachments = { { id = "0", filename = "clip.mp3" } } } })
assert(voice.body.flags == 8192 and voice.body.attachments[1].duration_secs == 60)
assert(send({ body = { content = "hi", attachments = { { filename = "clip.mp3" } } } }) == nil)
assert(send({ body = { content = "", attachments = { { filename = "photo.png" } } } }) == nil)

local history = intercepts.GET.response({}, {
	status = 200,
	body = {
		{ flags = 0, attachments = { { content_type = "audio/mpeg", filename = "song.mp3" } } },
		{ flags = 0, attachments = { { content_type = "image/png", filename = "a.png" } } },
	},
})
assert(history.body[1].flags == 8192 and history.body[1].attachments[1].waveform)
assert(history.body[2].flags == 0)

local live = gateway({ type = "MESSAGE_CREATE", data = { flags = 0, attachments = { { filename = "memo.m4a" } } } })
assert(live and live.flags == 8192)
assert(gateway({ type = "MESSAGE_CREATE", data = { flags = 0, attachments = {} } }) == nil)

local function voice_message(id, attachment)
	return {
		id = id,
		channel_id = "5",
		flags = 8192,
		attachments = { { id = attachment, url = $"https://cdn.discordapp.com/attachments/5/{attachment}/v.ogg" } },
	}
end
intercepts.GET.response({}, { status = 200, body = { voice_message("300", "301"), voice_message("100", "101") } })
gateway({ type = "MESSAGE_CREATE", data = voice_message("200", "201") })
local finished = { state = "finish", id = "101", url = "https://cdn.discordapp.com/attachments/5/101/v.ogg", title = "Voice Message" }
playback(finished)
assert(#streams == 0)
values.autoplay = true
playback({ state = "stop", id = "101", url = finished.url })
assert(#streams == 0)
playback(finished)
assert(streams[1].id == "201" and streams[1].url:find("/201/"))
playback({ state = "finish", id = "301", url = "https://cdn.discordapp.com/attachments/5/301/v.ogg" })
assert(#streams == 1 and requests[1]:find("^/channels/5/messages%?after=301"))
playback({ state = "finish", id = "701", url = "https://cdn.discordapp.com/attachments/7/701/v.ogg" })
assert(streams[2].id == "901")
playback({ state = "finish", id = "901", url = "https://cdn.discordapp.com/attachments/7/901/v.ogg" })
assert(#streams == 2)

changes.speed()
assert(refreshes >= 3)
print("voice-message-tools ok")
