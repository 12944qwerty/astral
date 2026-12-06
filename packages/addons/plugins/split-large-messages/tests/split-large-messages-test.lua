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
assert(changed.body.content:sub(-9) == "xxxxxxxxx", "it splits at a new line and drops the trailing break")
assert(#requests == 1 and requests[1].body.content:sub(1, 7) == "line 41", "the rest follows as its own message")
assert(timers[1] == 5250, "slowmode stretches the delay")

requests = {}
local paragraphs = string.rep("p", 1200) .. "\n\n" .. string.rep("q", 500) .. "\n" .. string.rep("r", 900)
local by_paragraph = send(paragraphs)
assert(by_paragraph.body.content == string.rep("p", 1200), "a blank line beats a later line break")
assert(requests[1].body.content:sub(1, 1) == "q", "the next part starts after the blank line")

requests = {}
local code = {}
for index = 1, 80 do
	code[index] = string.format("local value_%02d = %s", index, string.rep("1", 20))
end
local fenced = send("```lua\n" .. table.concat(code, "\n") .. "\n```")
assert(fenced.body.content:sub(-4) == "\n```", "a part that ends inside a code block closes it")
assert(requests[1].body.content:sub(1, 7) == "```lua\n", "the next part reopens it with its language")
assert(#fenced.body.content <= 2000, "the closing fence fits within the limit")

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
