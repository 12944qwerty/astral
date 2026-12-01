local callback
local haptics = {}
local values = {}

local changes = {}
astral = {
	i18n = {
		t = function(key)
			return key
		end,
	},
	settings = {
		values = values,
		choice = function(key, _, _, fallback)
			values[key] = fallback
		end,
		switch = function(key, _, fallback)
			values[key] = fallback
		end,
		on_change = function(key, fn)
			changes[key] = fn
		end,
		option = function(value, title)
			return { value = value, title = title }
		end,
		section = function()
			return {
				choice = function(_, key, _, _, fallback)
					values[key] = fallback
				end,
				switch = function(_, key, _, fallback)
					values[key] = fallback
				end,
			}
		end,
	},
	ui = {
		haptic = function(strength)
			haptics[#haptics + 1] = strength
		end,
	},
	discord = {
		muted = function(channel)
			return channel == "muted"
		end,
		ignored = function(author)
			return author == "ignored"
		end,
	},
	events = {
		on = function(event, handler)
			assert(event == "message.create")
			callback = handler
			return 1
		end,
	},
}

dofile(arg[1])

assert(callback)
callback({ message_id = "m1", from_me = false, mentioned = true, direct = false, open = false })
assert(haptics[1] == "medium")
callback({ message_id = "m2", from_me = true, mentioned = true, direct = false, open = false })
callback({ message_id = "m3", from_me = false, mentioned = true, direct = false, open = true })
assert(#haptics == 1)
values.openChannel = true
callback({ message_id = "m4", from_me = false, mentioned = true, direct = false, open = true })
assert(#haptics == 2)
callback({ message_id = "m4", from_me = false, mentioned = true, direct = false, open = false })
assert(#haptics == 2)
callback({ message_id = "m5", from_me = false, mentioned = false, direct = true, open = false })
assert(#haptics == 3)
values.directMessages = false
callback({ message_id = "m6", from_me = false, mentioned = false, direct = true, open = false })
assert(#haptics == 3)
values.strength = "heavy"
callback({ message_id = "m7", from_me = false, mentioned = true, direct = false, open = false })
assert(haptics[4] == "heavy")
callback({ message_id = "m8", from_me = false, mentioned = false, everyone = true, direct = false, open = false })
assert(#haptics == 5)
callback({ message_id = "m9", from_me = false, role_mentioned = true, direct = false, open = false })
assert(#haptics == 6)
callback({ message_id = "m10", channel_id = "muted", mentioned = true, direct = false, open = false })
callback({ message_id = "m11", author_id = "ignored", mentioned = true, direct = false, open = false })
assert(#haptics == 6)
callback({ message_id = "m10", channel_id = "other", mentioned = true, direct = false, open = false })
assert(#haptics == 7)

changes.strength("heavy")
assert(haptics[#haptics] == "heavy")
print("mention-haptics ok")
