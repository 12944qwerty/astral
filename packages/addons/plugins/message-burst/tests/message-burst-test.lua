local gateway
local intercept
local requests = {}
local responses = {}
local now = 0
local values = { window = 3 }
local section = { switch = function() end }
astral = {
	log = function() end,
	HOLD = "hold",
	Event = { Gateway = "gateway" },
	i18n = { t = |key| -> key },
	settings = { values = values, section = || -> section, number = function() end },
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		me = || -> "1",
		request = function(request, done)
			requests[#requests + 1] = request
			done({ ok = true, status = 200, body = { id = "10", content = request.body.content } })
		end,
	},
	net = {
		HOLD = "hold",
		intercept = function(definition)
			intercept = definition
		end,
		respond = function(id, response)
			responses[#responses + 1] = { id = id, response = response }
		end,
		release = function() end,
	},
	json = { decode = |value| -> value, encode = |value| -> value },
	snowflake = { timestamp = |id| -> tonumber(id) * 1000 },
	time = { now_ms = || -> now },
}
dofile(arg[1])

local function send(content, extra)
	local body = { content = content, nonce = "n" }
	for key, value in pairs(extra or {}) do
		body[key] = value
	end
	return intercept.request({ id = "r", path = "/api/v9/channels/5/messages", body = body })
end

gateway({ type = "MESSAGE_CREATE", data = { id = "10", channel_id = "5", author = { id = "1" }, content = "first" } })
now = 12000
assert(send("second") == "hold", "a quick follow-up is held")
assert(requests[1].method == "PATCH" and requests[1].path == "/channels/5/messages/10", "it edits the previous message")
assert(requests[1].body.content == "first\nsecond", "joined with a new line")
assert(responses[1].response.body.nonce == "n", "the held send is answered with the edit")

now = 20000
assert(send("late") == nil, "outside the burst window it sends normally")
now = 12000
assert(send("reply", { message_reference = { message_id = "9" } }) == nil, "replies send normally")
gateway({ type = "MESSAGE_CREATE", data = { id = "11", channel_id = "5", author = { id = "2" }, content = "other" } })
assert(send("after someone else") == nil, "someone else's message breaks the burst")
print("message-burst ok")
