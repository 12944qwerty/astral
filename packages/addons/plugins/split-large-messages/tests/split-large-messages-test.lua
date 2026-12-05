local gateway
local intercept
local requests = {}
local timers = {}
local stored = {}
local values = { mode = "newlines", delay = 1 }
local section = { choice = function() end }
astral = {
	log = function() end,
	Permission = { MANAGE_MESSAGES = 8192, MANAGE_CHANNELS = 16 },
	Event = { Gateway = "gateway" },
	i18n = { t = |key| -> key },
	settings = { values = values, section = || -> section, number = function() end, option = |value| -> value },
	storage = {
		get = |key| -> stored[key],
		set = function(key, value)
			stored[key] = value
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		me = || -> "1",
		channel_guild = || -> "9",
		permissions = || -> 0,
		stored = || -> { rate_limit_per_user = 5 },
		request = function(request, done)
			requests[#requests + 1] = request
			done({ ok = true, status = 200 })
		end,
	},
	net = {
		intercept = function(definition)
			intercept = definition
		end,
	},
	ui = { toast = function() end },
	json = { decode = |value| -> value, encode = |value| -> value },
	time = {
		after = function(ms, fn)
			timers[#timers + 1] = ms
			fn()
		end,
	},
}
dofile(arg[1])

local function send(content)
	return intercept.request({ path = "/api/v9/channels/5/messages", body = { content = content, nonce = "n" } })
end

assert(send(string.rep("a", 2000)) == nil, "messages at the limit pass untouched")

local lines = {}
for index = 1, 60 do
	lines[index] = string.format("line %02d %s", index, string.rep("x", 40))
end
local changed = send(table.concat(lines, "\n"))
assert(changed and #changed.body.content <= 2000, "the first part fits")
assert(changed.body.content:sub(-1) == "\n", "it splits at a new line")
assert(#requests == 1 and requests[1].body.content:sub(1, 7) == "line 41", "the rest follows as its own message")
assert(timers[1] == 5250, "slowmode stretches the delay")

gateway({ type = "READY", data = { user = { id = "1", premium_type = 2 } } })
assert(stored.premium_type == 2, "Nitro is remembered")
requests = {}
assert(send(string.rep("b", 3000)) == nil, "Nitro raises the limit")

values.mode = "characters"
local exact = send(string.rep("c", 4500))
assert(#exact.body.content == 4000 and #requests[1].body.content == 500, "strict mode cuts at the limit")
local emoji = send(string.rep("😀", 2100))
assert(utf8.len(emoji.body.content) == 2000, "emoji count as two units")
values.maxParts = 2
requests = {}
assert(send(string.rep("d", 12001)) == nil and #requests == 0, "more parts than the cap are left to Discord")
print("split-large-messages ok")
