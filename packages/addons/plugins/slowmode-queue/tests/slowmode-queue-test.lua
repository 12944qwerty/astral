local intercept
local now = 0
local timers = {}
local toasts = {}
local released = {}
local responded = {}
local rate = 10
local granted = 0
astral = {
	Permission = { ADMINISTRATOR = 8, MANAGE_CHANNELS = 16, MANAGE_MESSAGES = 8192 },
	i18n = { t = |key, values| -> values and $"{key}:{values.seconds}" or key },
	permissions = {
		any = function(value, ...)
			for _, bit in ipairs({ ... }) do
				if value & bit != 0 then
					return true
				end
			end
			return false
		end,
	},
	discord = {
		me = || -> "1",
		channel_guild = |channel| -> channel == "5" and "9" or nil,
		permissions = || -> granted,
		stored = |table, key| -> table == "channels" and key == "9:5" and { rate_limit_per_user = rate } or nil,
	},
	time = {
		now_ms = || -> now,
		after = function(delay, fn)
			timers[#timers + 1] = { at = now + delay, fn = fn }
		end,
	},
	toasts = {
		show = function(options)
			local toast = { options = options, content = options.content }
			toast.update = function(self, changes)
				self.content = changes.content
			end
			toast.close = function(self)
				self.closed = true
			end
			toasts[#toasts + 1] = toast
			return toast
		end,
	},
	net = {
		HOLD = "hold",
		intercept = function(definition)
			intercept = definition
		end,
		release = function(id)
			released[#released + 1] = id
		end,
		respond = function(id, response)
			responded[#responded + 1] = { id = id, response = response }
		end,
	},
	json = { decode = |value| -> value, encode = |value| -> value },
}
dofile(arg[1])

local function advance(to)
	now = to
	local due = timers
	timers = {}
	for _, timer in ipairs(due) do
		if timer.at <= now then
			timer.fn()
		else
			timers[#timers + 1] = timer
		end
	end
end

local function send(id, channel)
	return intercept.request({ id = id, path = $"/api/v9/channels/{channel or "5"}/messages" })
end

local function answer(id, status, body)
	intercept.response({ id = id, path = "/api/v9/channels/5/messages" }, { status = status, body = body })
end

assert(send("a") == nil, "the first send goes straight out")
answer("a", 200)
now = 3000
assert(send("b") == "hold", "a send during slowmode is held")
assert(toasts[1].content == "WAITING:7", "the toast counts down the seconds left")
assert(send("c") == "hold", "a later send lines up behind it")
assert(#toasts == 1, "only the head of the line shows a countdown")
advance(4000)
assert(toasts[1].content == "WAITING:6", "the countdown ticks")
for step = 5000, 10000, 1000 do
	advance(step)
end
advance(10400)
assert(released[1] == "b" and toasts[1].closed, "the held send goes out when slowmode ends")
answer("b", 200)
assert(#toasts == 2 and toasts[2].content == "WAITING:10", "the next send waits a full cooldown")
toasts[2].options.buttons[1].on_press()
assert(responded[1].id == "c" and responded[1].response.status == 429, "cancel fails the held send")
assert(toasts[2].closed, "cancel closes the toast")

now = 30000
assert(send("d", "6") == nil, "channels outside a server never wait")
rate = 0
assert(send("e") == nil, "channels without slowmode never wait")
answer("e", 200)
rate = 10
granted = 8192
now = 31000
assert(send("f") == nil, "members who manage messages are exempt")
granted = 0
answer("f", 429, { code = 20016, retry_after = 5 })
now = 32000
assert(send("g") == "hold", "a slowmode error teaches the cooldown")
print("slowmode-queue ok")
