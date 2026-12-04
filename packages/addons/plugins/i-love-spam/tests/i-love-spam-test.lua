local gateway
local intercepts = {}
astral = {
	log = function() end,
	Event = { Gateway = "gateway" },
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	net = {
		intercept = function(definition)
			intercepts[#intercepts + 1] = definition
		end,
	},
	json = {
		decode = |text| -> text,
		encode = |value| -> value,
	},
}
dofile(arg[1])

local SPAMMER = 1048576
local message = {
	author = { id = "1", public_flags = SPAMMER + 64 },
	referenced_message = { author = { id = "2", public_flags = SPAMMER } },
}
local replaced = gateway({ type = "MESSAGE_CREATE", data = message })
assert(replaced == message, "a spammer's message is replaced")
assert(message.author.public_flags == 64, "only the spammer flag is cleared")
assert(message.referenced_message.author.public_flags == 0, "replies are cleared too")

assert(gateway({ type = "MESSAGE_CREATE", data = { author = { id = "3", public_flags = 64 } } }) == nil, "clean messages pass untouched")

local ready = { users = { { id = "4", flags = SPAMMER } } }
assert(gateway({ type = "READY", data = ready }) == ready and ready.users[1].flags == 0, "READY users are cleared")

local history = { { author = { id = "5", public_flags = SPAMMER } } }
local changed = intercepts[1].response({}, { status = 200, body = history })
assert(changed and history[1].author.public_flags == 0, "history is cleared")
assert(intercepts[1].response({}, { status = 200, body = { { author = { id = "6" } } } }) == nil, "clean history is untouched")
print("i-love-spam ok")
