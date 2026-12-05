local gateway
local action
local requests = {}
local saved_flags = nil
local toasts = {}
local values = {}
local section = {
	switch = function(_, key, _, default)
		if values[key] == nil then
			values[key] = default
		end
	end,
	choice = function(_, key, _, _, default)
		if values[key] == nil then
			values[key] = default
		end
	end,
}
astral = {
	log = function() end,
	Event = { Gateway = "gateway" },
	i18n = { t = |key| -> key },
	settings = {
		values = values,
		section = || -> section,
		option = |value| -> value,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		request = function(request, done)
			requests[#requests + 1] = request
			local flags = request.body.flags or saved_flags
			done({ ok = true, status = 200, body = flags and $"\{\"flags\":{flags}}" or "{}" })
		end,
	},
	json = {
		decode = function(text)
			local flags = text:match('"flags":(%d+)')
			return { flags = flags and tonumber(flags) }
		end,
	},
	ui = {
		menu_action = function(_, fn, options)
			action = { press = fn, when = options.when }
		end,
		toast = function(title)
			toasts[#toasts + 1] = title
		end,
	},
}
dofile(arg[1])

gateway({ type = "GUILD_CREATE", data = { id = "1" } })
assert(#requests == 0, "nothing applies before READY")
gateway({ type = "READY", data = { guilds = { { id = "2" }, { id = "3", unavailable = true } } } })
gateway({ type = "GUILD_CREATE", data = { id = "3" } })
assert(#requests == 0, "a server coming back from an outage is not new")
gateway({ type = "GUILD_CREATE", data = { id = "4" } })
assert(#requests == 1 and requests[1].path == "/users/@me/guilds/4/settings", "a joined server gets the defaults")
local body = requests[1].body
assert(body.muted and body.suppress_everyone and body.suppress_roles and body.mute_scheduled_events, "defaults mute and suppress")
assert(body.notify_highlights == 1 and body.message_notifications == nil, "server default keeps message notifications")
assert(#toasts == 0, "joining applies quietly")

values.messages = "1"
values.mute = false
assert(action.when({ guild_id = "2" }) and not action.when({ title = "x" }), "the menu row needs a server")
action.press({ guild_id = "2" })
assert(requests[2].body.message_notifications == 1 and requests[2].body.muted == false, "the menu applies current settings")
assert(toasts[1] == "APPLIED", "the menu confirms")

saved_flags = 2048 | 16384
gateway({ type = "GUILD_CREATE", data = { id = "5" } })
assert(#requests == 4 and requests[4].body.flags == 2048 | 8192, "a server that hides channels is switched to show them all")
saved_flags = 2048
gateway({ type = "GUILD_CREATE", data = { id = "6" } })
assert(#requests == 5, "servers without channel picking need no second request")
saved_flags = 16384
values.showAllChannels = false
gateway({ type = "GUILD_CREATE", data = { id = "7" } })
assert(#requests == 6, "the switch can keep channel picking")
print("new-guild-settings ok")
