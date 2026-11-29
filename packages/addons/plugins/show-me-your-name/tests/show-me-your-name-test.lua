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

local relabel = nil
local stored = {}
local messages = {
	["c:m1"] = { type = 0, author = { id = "u1", username = "kode", global_name = "Kode Toad" } },
	["c:m2"] = {
		type = 0,
		author = { id = "u2", username = "rae", global_name = "Rae" },
		reference = { channel_id = "c", message_id = "m1" },
	},
	["c:m3"] = { type = 24, author = { id = "u3", username = "automod" } },
	["c:m4"] = { type = 0, author = { id = "u4", username = "same", global_name = "same" } },
	["c:m5"] = { type = 0, author = { id = "u5" } },
	["c:m6"] = { type = 0, author = { id = "u6", global_name = "Warm Cache Name" } },
}
local nicknames = { u2 = "Rae Friend" }
local users = {
	u1 = { id = "u1", username = "kode", global_name = "Kode Toad" },
	u5 = { id = "u5", username = "cold_user" },
	u6 = { id = "u6", username = "warm_cache_user", global_name = "Warm Cache Name" },
}

astral = {
	log = function() end,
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
		choice = function(key, _, _, default)
			return stored[key] or default
		end,
	},
	ui = {
		relabel = function(_, fn)
			relabel = fn
		end,
	},
	discord = {
		permission = {},
		message = function(channel, message)
			return messages[channel .. ":" .. message]
		end,
		nickname = function(user)
			return nicknames[user]
		end,
		user = function(user)
			return users[user]
		end,
	},
}

dofile(arg[2])
local NodeKind = astral.NodeKind
dofile(arg[1])

local function label(kind, message, text)
	return relabel({ kind = kind, text = text, channel_id = "c", message_id = message, user_id = "u5" })
end

local function expect(name, actual, wanted)
	assert(actual == wanted, name .. ": expected " .. tostring(wanted) .. ", got " .. tostring(actual))
end

expect("nick then user", label(NodeKind.Author, "m1", "Kode Toad"), "Kode Toad (@kode)")
expect("friend nickname", label(NodeKind.Author, "m2", "Rae"), "Rae Friend (@rae)")
expect("automod untouched", label(NodeKind.Author, "m3", "AutoMod"), nil)
expect("same name untouched", label(NodeKind.Author, "m4", "same"), "same")
expect("partial author cache", label(NodeKind.Author, "m5", "Cold User"), "Cold User (@cold_user)")
expect(
	"partial author with global name",
	label(NodeKind.Author, "m6", "Warm Cache Name"),
	"Warm Cache Name (@warm_cache_user)"
)
expect(
	"missing message cache",
	relabel({ kind = NodeKind.Author, text = "Cold User", channel_id = "c", message_id = "missing", user_id = "u5" }),
	"Cold User (@cold_user)"
)
expect("replies off", label(NodeKind.Reply, "m2", "Kode Toad"), nil)
astral.on_setting("inReplies", true)
expect("reply author", label(NodeKind.Reply, "m2", "@Kode Toad"), "@Kode Toad (@kode)")
astral.on_setting("mode", "user-nick")
expect("user then nick", label(NodeKind.Author, "m1", "Kode Toad"), "@kode (Kode Toad)")
astral.on_setting("mode", "user")
expect("user only", label(NodeKind.Author, "m1", "Kode Toad"), "@kode")
astral.on_setting("displayNames", true)
astral.on_setting("friendNicknames", false)
astral.on_setting("mode", "nick-user")
expect("global names", label(NodeKind.Author, "m2", "Rae"), "Rae")
print("show-me-your-name ok")
