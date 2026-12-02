local values, stored, rates, inserts, intercepts = {}, {}, {}, {}, {}
local gateway, refreshes, changes = nil, 0, {}

local section = {}
function section.choice(_, key, _, _, default)
	values[key] = default
end
function section.switch(_, key, _, default)
	values[key] = default
end

astral = {
	i18n = {
		t = function(key, fields)
			return fields and (key .. ":" .. fields.speed) or key
		end,
	},
	settings = {
		values = values,
		section = function()
			return section
		end,
		option = function(value, title)
			return { value = value, title = title }
		end,
		set = function(key, value)
			values[key] = value
		end,
		on_change = function(key, fn)
			changes[key] = fn
		end,
	},
	storage = {
		get = function(key)
			return stored[key]
		end,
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
			refreshes = refreshes + 1
		end,
	},
	net = {
		intercept = function(spec)
			intercepts[spec.method] = spec
		end,
	},
	json = {
		decode = function(value)
			return value
		end,
		encode = function(value)
			return value
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	Event = { Gateway = "gateway" },
	InsertNodeType = { View = "view", Text = "text" },
	Align = { Center = "center" },
	Justify = { Center = "center" },
}
dofile(arg[1])

local play = inserts.Play
assert(play and inserts.Pause)
assert(rates[1] == 1)
rates = {}
local pill = play.build({ channel_id = "1" })
assert(pill.children[1].text == "1×" and rates[1] == 1)
play.press({ channel_id = "1" }, "speed")
assert(values.speed == "1.5" and rates[2] == 1.5 and refreshes == 1)
assert(play.build({ channel_id = "1" }).children[1].text == "1.5×")

values.perChat = true
play.press({ channel_id = "2" }, "speed")
assert(values.speed == "1.5" and stored.chatSpeeds["2"] == "2.0" and rates[#rates] == 2)
assert(play.build({ channel_id = "1" }).children[1].text == "1.5×" and rates[#rates] == 1.5)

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

changes.speed()
assert(refreshes >= 3)
print("voice-message-tools ok")
