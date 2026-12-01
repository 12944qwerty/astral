local function english_strings()
	local strings = {}
	local folder = arg[1]:match("(.*/)") or "./"
	local file = io.open(folder .. "i18n/en-US.toml")
	if file then
		for line in file:lines() do
			local key, value = line:match('^([%w_]+) = "(.*)"$')
			if key then
				strings[key] = value
			end
		end
		file:close()
	end
	return strings
end

local english = english_strings()

local decorator, stored = nil, {}
local gateway_callback, gateway_types
local requests, logs = {}, {}
local current_time, refresh_count = 100000, 0
local timers = {}
astral = {
	log = function(message)
		logs[#logs + 1] = message
	end,
	i18n = {
		t = function(key)
			return english[key] or key
		end,
	},
	settings = {
		switch = function(key, _, default)
			if stored[key] == nil then
				return default
			end
			return stored[key]
		end,
	},
	ui = {
		decorate = function(_, fn)
			decorator = fn
		end,
		refresh = function()
			refresh_count = refresh_count + 1
		end,
	},
	Event = {
		Gateway = "gateway",
	},
	events = {
		on = function(_, callback, types)
			gateway_callback = callback
			gateway_types = types
		end,
	},
	time = {
		now_ms = function()
			return current_time
		end,
		after = function(delay, callback)
			local timer = { delay = delay, callback = callback, cancelled = false }
			timers[#timers + 1] = timer
			return timer
		end,
		cancel = function(timer)
			timer.cancelled = true
		end,
	},
	discord = {
		permission = {
			KICK_MEMBERS = 2,
			BAN_MEMBERS = 4,
			ADMINISTRATOR = 8,
			MANAGE_CHANNELS = 16,
			MANAGE_GUILD = 32,
			MANAGE_MESSAGES = 8192,
			MUTE_MEMBERS = 1 << 22,
			DEAFEN_MEMBERS = 1 << 23,
			MOVE_MEMBERS = 1 << 24,
			MANAGE_ROLES = 1 << 28,
			MANAGE_WEBHOOKS = 1 << 29,
			MODERATE_MEMBERS = 1 << 40,
		},
		guild = function()
			return {
				id = "g",
				owner_id = "owner",
				roles = {
					r1 = { name = "Dev", position = 2, colors = { primary_color = 0x2D7FD0 } },
					r2 = {
						name = "Holo",
						position = 3,
						colors = { primary_color = 0xA9C9FF, secondary_color = 0xFFBBEC, tertiary_color = 0xFFC3A0 },
					},
				},
			}
		end,
		member = function(_, user)
			if user == "owner" then
				return { roles = { "r1" } }
			end
			return { roles = { "r2" } }
		end,
		permissions = function(_, user)
			if user == "mod" or user == "owner" then
				return 8192
			end
			return 0
		end,
		message = function()
			return { author = { bot = false } }
		end,
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
	},
}
dofile(arg[2])
dofile(arg[1])
local function node(user)
	return { user_id = user, guild_id = "g", channel_id = "c", message_id = "m" }
end

local function expect(label, pills, wanted)
	pills = pills or {}
	assert(#pills == #wanted, label .. ": expected " .. #wanted .. " pills, got " .. #pills)
	for index, want in ipairs(wanted) do
		local pill = pills[index]
		assert(pill.text == want.text, label .. ": text " .. tostring(pill.text))
		assert(pill.color == want.color, label .. ": colour " .. string.format("%08X", pill.color))
		assert(pill.shape == want.shape, label .. ": shape " .. tostring(pill.shape))
		assert((pill.colors and #pill.colors or 0) == (want.stops or 0), label .. ": gradient stops")
		assert((pill.sheen == true) == (want.sheen == true), label .. ": sheen")
		assert((pill.joins_badge == true) == (want.text == "Mod" or want.text == "Owner"), label .. ": joins badge")
	end
end

expect("owner", decorator(node("owner")), { { text = "Owner", color = 0xFF2D7FD0, shape = "pill" } })
expect("mod", decorator(node("mod")), { { text = "Mod", color = 0xFFA9C9FF, shape = "pill", stops = 3, sheen = true } })
expect("member", decorator(node("member")), {})
astral.on_setting("showRoleName", true)
expect("owner with role", decorator(node("owner")), {
	{ text = "Owner", color = 0xFF2D7FD0, shape = "pill" },
	{ text = "Dev", color = 0xFF2D7FD0, shape = "pill" },
})
astral.on_setting("useOpTagStyle", true)
expect("mod as original poster", decorator(node("mod")), {
	{ text = "Mod", color = 0xFFA9C9FF, shape = "op", stops = 3, sheen = true },
	{ text = "Holo", color = 0xFFA9C9FF, shape = "pill", stops = 3, sheen = true },
})
astral.on_setting("useRoleColor", false)
expect("tag colour without role colour", decorator(node("mod")), {
	{ text = "Mod", color = 0xFF4E7FFF, shape = "op" },
	{ text = "Holo", color = 0xFFA9C9FF, shape = "pill", stops = 3, sheen = true },
})
astral.on_setting("OWNER", false)
expect("owner with the owner tag off", decorator(node("owner")), {
	{ text = "Dev", color = 0xFF2D7FD0, shape = "pill" },
})
expect("mod unaffected", decorator(node("mod")), {
	{ text = "Mod", color = 0xFF4E7FFF, shape = "op" },
	{ text = "Holo", color = 0xFFA9C9FF, shape = "pill", stops = 3, sheen = true },
})
assert(gateway_callback ~= nil)
assert(#gateway_types == 1 and gateway_types[1] == "READY")
assert(#requests == 1)
assert(requests[1].options.method == "GET")
assert(requests[1].options.path == "/users/@me")

gateway_callback({ type = "READY", data = {} })
assert(#requests == 1)
requests[1].callback({ ok = false, status = 0 })
assert(#timers == 1 and timers[1].delay == 1000)
timers[1].callback()
assert(#requests == 2)
requests[2].callback({ ok = false, status = 0 })
assert(#timers == 2 and timers[2].delay == 3000)
gateway_callback({ type = "READY", data = {} })
assert(timers[2].cancelled and #requests == 3)
requests[3].callback({ ok = true, status = 200 })
assert(refresh_count == 1)

gateway_callback({ type = "MESSAGE_CREATE", data = {} })
assert(#requests == 3)
current_time = current_time + 1000
gateway_callback({ type = "READY", data = {} })
assert(#requests == 3)
current_time = current_time + 300000
gateway_callback({ type = "READY", data = {} })
assert(#requests == 4)
requests[4].callback({ ok = false, status = 503 })
assert(refresh_count == 1 and #timers == 2)
assert(logs[#logs]:find("503", 1, true) ~= nil)
gateway_callback({ type = "READY", data = {} })
assert(#requests == 5)
requests[5].callback({ ok = false, status = 0 })
assert(#timers == 3 and timers[3].delay == 1000)
timers[3].callback()
assert(#requests == 6)
requests[6].callback({ ok = false, status = 0 })
assert(#timers == 4 and timers[4].delay == 3000)
timers[4].callback()
assert(#requests == 7)
requests[7].callback({ ok = false, status = 0 })
assert(#timers == 5 and timers[5].delay == 10000)
timers[5].callback()
assert(#requests == 8)
requests[8].callback({ ok = false, status = 0 })
assert(#timers == 5)
gateway_callback({ type = "READY", data = {} })
assert(#requests == 9)
requests[9].callback({ ok = true, status = 200 })
assert(refresh_count == 2)
print("more-user-tags ok")
