local recording, cleared, opened, mounted
local entries = {
	{ id = 1, method = "GET", url = "https://discord.com/api/v9/users/@me", status = 200, duration_ms = 42, outcome = "network" },
	{ id = 2, method = "POST", url = "https://discord.com/api/v9/channels/1/messages", request = { content = "hi" } },
}

local function element(kind)
	return function(first, second, third)
		return { kind = kind, first = first, second = second, third = third }
	end
end

astral = {
	i18n = { t = |key| -> key },
	SheetColor = { Muted = "muted" },
	ButtonStyle = { Danger = "danger" },
	json = { encode = || -> "{}" },
	client = {
		set_network_recording = function(on)
			recording = on
		end,
		network_requests = || -> entries,
		clear_network = function()
			cleared = true
		end,
	},
	ui = {
		build = {
			text = element("text"),
			heading = element("heading"),
			code = element("code"),
			column = element("column"),
			button = element("button"),
			buttons = element("buttons"),
		},
		mount = function(render, state, actions)
			mounted = { render = render, state = state, actions = actions }
		end,
	},
	settings = {
		switch = |_, _, default| -> default,
		on_change = function() end,
		button = function(_, _, fn)
			opened = fn
		end,
	},
}

dofile(arg[1])

assert(recording == false, "recording starts off")
opened()
local list = mounted.render(mounted.state)
assert(#list.items == 2, "lists every request")
assert(list.items[1].second[1].first == "POST /v9/channels/1/messages", "newest request first, path after /api")
assert(list.items[2].second[2].first == "200 · 42 ms · network", "summarises status, time and outcome")

local changes = mounted.actions.open(mounted.state, nil, "2")
mounted.state.selected = changes.selected
local detail = mounted.render(mounted.state)
assert(detail.title == "/v9/channels/1/messages", "opens the request")
local blocks = 0
for detail.items as item do
	if item then
		blocks += 1
	end
end
assert(blocks == 3, "shows only the parts the request has")

mounted.actions.clear(mounted.state)
assert(cleared, "clears the recording")
print("network-inspector ok")
