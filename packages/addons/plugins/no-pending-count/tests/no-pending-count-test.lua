local patcher
local gateway
local values = { friendRequests = true, messageRequests = true }
local listeners = {}
local stored = {
	relationships = { { key = "1", value = { id = "1", type = 3 } }, { key = "2", value = { id = "2", type = 1 } } },
	channels = { { key = "0:5", value = { id = "5", is_message_request = true } } },
}
local labels = { [10] = "4 mentions" }
astral = {
	PatchNodeType = { Text = "text" },
	Event = { Gateway = "gateway" },
	i18n = { t = |key| -> key },
	settings = {
		values = values,
		switch = function() end,
		on_change = function(key, fn)
			listeners[key] = fn
		end,
	},
	discord = { stored_scan = |table_name| -> stored[table_name] },
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	ui = {
		patch = function(_, fn)
			patcher = fn
		end,
		node = |id| -> labels[id] and { label = labels[id], children = {} },
		refresh = function() end,
	},
}
dofile(arg[1])

local function badge()
	return patcher({ node = 10 })
end

assert(badge().label.text == "2", "takes friend and message requests off the bell count")
values.messageRequests = false
assert(badge().label.text == "3", "keeps message requests when that switch is off")
values.friendRequests = false
assert(badge() == nil, "leaves the count alone with both switches off")
values.friendRequests, values.messageRequests = true, true

gateway({ type = "READY", data = { relationships = { { id = "7", type = 3 }, { id = "8", type = 3 } }, private_channels = {} } })
assert(badge().label.text == "2", "READY replaces the stored requests")
gateway({ type = "RELATIONSHIP_REMOVE", data = { id = "7" } })
gateway({ type = "RELATIONSHIP_ADD", data = { id = "9", type = 1 } })
assert(badge().label.text == "3", "tracks requests as they come and go")

labels[10] = "1 mention"
assert(badge().hidden, "hides the badge when only requests made it")
print("no-pending-count ok")
