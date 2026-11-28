local gateway, decorate, on_press
local tooltip_text
local values, change_handlers = {}, {}
local cached_messages = {}
local cache_lookups = {}

local function translate(key, replacements)
	local messages = {
		DURATION_SECONDS = function(arguments)
			local count = arguments.count
			return count .. (count == 1 and " second" or " seconds")
		end,
		DURATION_MILLISECONDS = function(arguments)
			local count = arguments.count
			return count .. (count == 1 and " millisecond" or " milliseconds")
		end,
		DURATION_JOIN_LAST = function(arguments)
			return arguments.earlier .. " and " .. arguments.later
		end,
		TOOLTIP_DELAYED = function(arguments)
			return "This message was sent with a delay of " .. arguments.duration .. "."
		end,
		TOOLTIP_CLOCK_AHEAD = function(arguments)
			return "This user's clock is " .. arguments.duration .. " ahead."
		end,
		TOOLTIP_OLD_ANDROID_CLIENT = function(_arguments)
			return "Old Discord Android client"
		end,
		TOOLTIP_WITH_OLD_ANDROID_CLIENT = function(arguments)
			return arguments.message .. " Old Discord Android client."
		end,
	}
	local message = messages[key]
	if type(message) == "function" then
		return message(replacements or {})
	end
	return key
end

local function pill(text, options)
	local result = { text = text, colors = options and options.colors }
	function result:shaped(shape)
		self.shape = shape
		return self
	end
	function result:text_colored(color)
		self.text_color = color
		return self
	end
	function result:on_press(action)
		self.action = action
		return self
	end
	return result
end

astral = {
	Pill = pill,
	Shape = { Bars = "bars", Text = "text" },
	Target = { MessageAuthor = "message_author" },
	Event = { Gateway = "gateway" },
	i18n = { t = translate },
	settings = {
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
		section = function()
			return { number = function() end, switch = function() end }
		end,
		on_change = function(key, fn)
			change_handlers[key] = fn
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		message = function(channel_id, message_id)
			cache_lookups[#cache_lookups + 1] = channel_id .. ":" .. message_id
			return cached_messages[message_id]
		end,
	},
	ui = {
		decorate = function(_, fn, pressed)
			decorate = fn
			on_press = pressed
		end,
		refresh = function() end,
		tooltip = function(text)
			tooltip_text = text
		end,
	},
}

dofile(arg[1])

local delayed = "1564475392000000123"
local sent = "1564475377319936000"
local fast = "1564475387805696000"
local ahead_nonce = "1564475412971520000"
local android_nonce = "1570646173377626112"

gateway({ type = "READY", data = { user = { id = "me" } } })
gateway({ type = "MESSAGE_CREATE", data = { id = delayed, nonce = sent, author = { id = "other" } } })
local marker = decorate({ message_id = delayed })
assert(marker.shape == "bars" and marker.action == "message-latency")
assert(marker.colors[1] == 0xFFF23F43 and marker.colors[2] == 0xFF949BA4 and marker.colors[3] == 0xFF949BA4)
values.milliseconds = true
marker = decorate({ message_id = delayed })
assert(marker.shape == "bars")
assert(marker.colors[1] == 0xFFF0B232 and marker.colors[2] == 0xFFF0B232 and marker.colors[3] == 0xFF949BA4)
on_press({ message_id = delayed }, "message-latency")
assert(tooltip_text == "This message was sent with a delay of 3 seconds and 500 milliseconds.")
assert(decorate({ message_id = "missing" }) == nil)

cached_messages["1564475392000000124"] = {
	id = "1564475392000000124",
	nonce = sent,
	author = { id = "other" },
}
marker = decorate({ message_id = "1564475392000000124", channel_id = "channel" })
assert(marker and marker.shape == "bars")
assert(cache_lookups[1] == "channel:1564475392000000124")
on_press({ message_id = "1564475392000000124", channel_id = "channel" }, "message-latency")
assert(tooltip_text == "This message was sent with a delay of 3 seconds and 500 milliseconds.")

gateway({ type = "MESSAGE_CREATE", data = { id = delayed, nonce = fast, author = { id = "other" } } })
assert(decorate({ message_id = delayed }) == nil)

values.milliseconds = false
gateway({ type = "MESSAGE_CREATE", data = { id = delayed, nonce = ahead_nonce, author = { id = "other" } } })
marker = decorate({ message_id = delayed })
assert(marker and marker.shape == "bars")
assert(marker.colors[1] == 0xFF949BA4 and marker.colors[2] == 0xFF949BA4 and marker.colors[3] == 0xFF949BA4)
on_press({ message_id = delayed }, "message-latency")
assert(tooltip_text == "This user's clock is 5 seconds ahead.")

gateway({
	type = "MESSAGE_CREATE",
	data = { id = delayed, nonce = android_nonce, author = { id = "other" } },
})
marker = decorate({ message_id = delayed })
assert(marker and marker.shape == "bars")
assert(marker.colors[1] == 0xFF23A55A and marker.colors[2] == 0xFF23A55A and marker.colors[3] == 0xFF949BA4)
on_press({ message_id = delayed }, "message-latency")
assert(tooltip_text == "Old Discord Android client")
values.legacy_android = false
change_handlers.legacy_android()
gateway({ type = "MESSAGE_CREATE", data = { id = delayed, nonce = android_nonce, author = { id = "other" } } })
assert(decorate({ message_id = delayed }) == nil)

gateway({ type = "MESSAGE_CREATE", data = { id = delayed, nonce = sent, author = { id = "me" } } })
values.ignore_self = true
change_handlers.ignore_self()
assert(decorate({ message_id = delayed }) == nil)
print("message-latency ok")
