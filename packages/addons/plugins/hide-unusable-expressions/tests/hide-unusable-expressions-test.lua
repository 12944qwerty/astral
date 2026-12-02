local values, patchers, changes, refreshes, requests, permissions, timers = {}, {}, {}, 0, {}, 0, {}
local emojis = {
	["11"] = { id = "11", guild_id = "1", animated = false, available = true },
	["12"] = { id = "12", guild_id = "1", animated = true, available = true },
	["13"] = { id = "13", guild_id = "1", animated = false, available = false },
	["31"] = { id = "31", guild_id = "2", animated = false, available = true },
	["99"] = { id = "99", animated = false },
}
local stickers = {
	["21"] = { id = "21", guild_id = "1", available = true },
	["41"] = { id = "41", guild_id = "2", available = true },
}
local section = {}
function section.switch(_, key, _, default)
	values[key] = default
end

astral = {
	i18n = {
		t = function(key)
			return key
		end,
	},
	settings = {
		values = values,
		section = function()
			return section
		end,
		on_change = function(key, fn)
			changes[key] = fn
		end,
	},
	discord = {
		emoji = function(id)
			return emojis[id]
		end,
		sticker = function(id)
			return stickers[id]
		end,
		me = function()
			return "9"
		end,
		request = function(options, callback)
			assert(options.path == "/users/@me")
			requests[#requests + 1] = callback
		end,
		guilds = function()
			return { { id = "1", name = "Home" }, { id = "2", name = "Zen 👋" } }
		end,
		guild = function(id)
			return id == "2" and { emojis = { { id = "31" } } } or { emojis = { { id = "11" } } }
		end,
		channel_guild = function(channel)
			if channel ~= "dm" then
				return "1"
			end
		end,
		permissions = function()
			return permissions
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	json = {
		decode = function(value)
			return value
		end,
	},
	ui = {
		patch = function(selector, fn)
			patchers[selector.within and ("within:" .. selector.within) or selector.id] = fn
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
}
dofile(arg[1])

local emoji = patchers["expression.emoji:custom:"]
local sticker = patchers["expression.sticker:"]
local function premium(kind)
	requests[#requests]({ ok = true, body = { premium_type = kind } })
end
local function hidden(fn, key, channel)
	local patch = fn({ key = key, channel_id = channel or "100" })
	return patch ~= nil and patch.hidden == true
end

assert(not hidden(emoji, "31"))
requests[1]({ ok = false, status = 401 })
assert(#timers == 1 and #requests == 1)
timers[1]()
assert(#requests == 2)
premium(0)
assert(refreshes == 1)
assert(not hidden(emoji, "11"))
assert(hidden(emoji, "12"))
assert(hidden(emoji, "13"))
assert(hidden(emoji, "31"))
assert(hidden(emoji, "11", "dm"))
assert(not hidden(emoji, "99") and not hidden(emoji, "404"))
assert(not hidden(sticker, "21") and hidden(sticker, "41") and not hidden(sticker, "404"))

premium(2)
assert(not hidden(emoji, "12"))
assert(hidden(emoji, "31"))
permissions = (1 << 18) | (1 << 37)
assert(not hidden(emoji, "31") and not hidden(sticker, "41"))
assert(not hidden(emoji, "31", "dm"))
assert(hidden(emoji, "13"))

premium(0)
values.emojis = false
assert(not hidden(emoji, "31"))
changes.emojis()
assert(refreshes == 4)
print("hide-unusable-expressions ok")
