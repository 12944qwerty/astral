package.path = arg[1]:match("^(.*)/[^/]+$") .. "/?.lua;" .. package.path
local gateway, transform, row_patch, row_insert
local sheets = {}
local values, stored, dispatched, actions = {}, {}, {}, {}
local cache = {
	["1"] = { id = "1", content = "hello", author = { id = "a" } },
	["2"] = { id = "2", content = "bot", author = { id = "b", bot = true } },
	["3"] = { id = "3", content = "first", author = { id = "a" } },
}
local strings = {
	MESSAGE_DELETED = "This message was deleted",
	EDITED_SUFFIX = " (edited)",
	DISMISS_MESSAGE = "Dismiss message",
	DELETED_ATTACHMENT_PREFIX = "(deleted) ",
}
astral = {
	log = function() end,
	i18n = {
		t = |key| -> strings[key] or key,
	},
	time = {
		now_ms = || -> 1000,
		iso = || -> "now",
		after = function() end,
	},
	settings = {
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
		section = function()
			local section = {}
			for _, name in ipairs({ "switch", "text", "color", "button" }) do
				section[name] = function() end
			end
			return section
		end,
		set = function(key, value)
			values[key] = value
		end,
	},
	storage = {
		get = |key| -> stored[key],
		set = function(key, value)
			stored[key] = value
		end,
	},
	json = {
		array = || -> {},
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		message = |_, id| -> cache[id],
		channel_guild = || -> "g",
		raw_message = function(_, id)
			local message = cache[id]
			return message and { id = message.id, content = message.content, flags = 4 } or nil
		end,
	},
	gateway = {
		dispatch = function(kind, data)
			dispatched[#dispatched + 1] = { kind = kind, data = data }
			return true
		end,
	},
	ui = {
		text_transform = function(fn)
			transform = fn
		end,
		refresh = function() end,
		patch = function(_, fn)
			row_patch = fn
		end,
		insert = function(_, fn)
			row_insert = fn
		end,
		sheet = function(spec, handler)
			local handle = { spec = spec, handler = handler }
			function handle.update(_, next_spec)
				handle.spec = next_spec
			end
			function handle.close() end
			sheets[#sheets + 1] = handle
			return handle
		end,
		message_action = function(label, fn, options)
			actions[#actions + 1] = { label = label, fn = fn, when = options.when }
		end,
	},
}
astral.discord.guilds = || -> { { id = "201", name = "Guild One" } }
astral.discord.guild = |id| -> id == "201" and { name = "Guild One" } or nil
astral.discord.user = |id| -> id == "101" and { global_name = "Friend" } or nil
astral.discord.stored_scan = function(name, prefix)
	if name == "relationships" then
		return { { key = "101", value = { id = "101", type = 1 } }, { key = "102", value = { id = "102", type = 2 } } }
	end
	if name == "channels" and prefix == "201" then
		return { { key = "201:301", value = { id = "301", name = "general", type = 0, position = 0 } } }
	end
	return {}
end
astral.discord.stored = function() return nil end
astral.SheetItemType = { Row = "row", Text = "text" }
astral.SheetColor = { Muted = "muted" }
astral.InsertNodeType = { View = "view" }
astral.InsertPosition = { Start = "start" }
dofile(arg[1])
assert(gateway({ type = "MESSAGE_DELETE", data = { channel_id = "c", id = "1" } }) == false)
assert(gateway({ type = "MESSAGE_DELETE", data = { channel_id = "c", id = "2" } }) == nil)
local deleted = transform({ { text = "hello" } }, { message_id = "1" })
assert(deleted[1].color == 0xFFF23F43 and deleted[2].text == "\nThis message was deleted")
assert(#dispatched == 0)
gateway({ type = "MESSAGE_UPDATE", data = { channel_id = "c", id = "3", content = "second" } })
local edited = transform({ { text = "second" } }, { message_id = "3" })
assert(
	edited[1].text == "first" and edited[1].strike and edited[2].text == " (edited)\n" and edited[3].text == "second"
)
values.editedText = "changed"
assert(transform({ { text = "second" } }, { message_id = "3" })[2].text == " changed\n")
values.editedText = nil
local bulk = gateway({ type = "MESSAGE_DELETE_BULK", data = { channel_id = "c", ids = { "2", "3" } } })
assert(bulk.ids[1] == "2" and #bulk.ids == 1)
assert(stored.log and stored.log.deleted["1"])
assert(transform({ { text = "x" } }, { message_id = "9" }) == nil)
local dismiss = actions[1]
assert(
	dismiss.label == "Dismiss message" and dismiss.when({ message_id = "1" }) and not dismiss.when({ message_id = "9" })
)
assert(row_patch({ message_id = "1" }) == nil)
values.deletedHighlight = true
assert(row_patch({ message_id = "1" }).background == "#26F23F43")
assert(row_insert({ message_id = "1" }).background == "#F23F43" and row_insert({ message_id = "1" }).absolute)
values.deletedHighlight = nil
dismiss.fn({ message_id = "1", channel_id = "c" })
assert(dispatched[1].kind == "MESSAGE_DELETE" and dispatched[1].data.id == "1")
assert(gateway({ type = "MESSAGE_DELETE", data = { channel_id = "c", id = "1" } }) == nil)
assert(transform({ { text = "hello" } }, { message_id = "1" }) == nil)
gateway({ type = "MESSAGE_CREATE", data = { id = "50", channel_id = "c", content = "fresh", author = { id = "u" } } })
assert(gateway({ type = "MESSAGE_DELETE", data = { channel_id = "c", id = "50" } }) == false)
assert(transform({ { text = "fresh" } }, { message_id = "50" })[1].color == 0xFFF23F43)
cache["60"] = {
	id = "60",
	content = "files",
	author = { id = "u" },
	attachments = {
		{ id = "f1", filename = "a.png", url = "https://cdn.discordapp.com/attachments/c/f1/a.png" },
		{ id = "f2", filename = "b.png" },
		{ id = "f3", filename = "clip.m4a", url = "https://audio-ssl.itunes.apple.com/clip.m4a" },
	},
}
gateway({
	type = "MESSAGE_UPDATE",
	data = { channel_id = "c", id = "60", attachments = { { id = "f2", filename = "b.png" } } },
})
local files = transform({ { text = "files" } }, { message_id = "60" })
assert(files[2].text == "\n(deleted) a.png" and files[3] == nil)
values.ignoreUsers = "77"
gateway({ type = "MESSAGE_CREATE", data = { id = "70", channel_id = "c", content = "skip", author = { id = "77" } } })
assert(gateway({ type = "MESSAGE_DELETE", data = { channel_id = "c", id = "70" } }) == nil)
values.ignoreUsers = nil
gateway({ type = "THREAD_DELETE", data = { id = "t1", guild_id = "g", parent_id = "p", type = 11, name = "talk" } })
assert(stored.deleted_channels[1].name == "talk" and stored.deleted_channels[1].thread)
cache["80"] = { id = "80", content = "- first\n- second", author = { id = "u" } }
gateway({ type = "MESSAGE_UPDATE", data = { channel_id = "c", id = "80", content = "- first\n- third" } })
assert(transform({ { text = "first" } }, { channel_id = "c", message_id = "80" }) == nil)
assert(stored.log.edits["80"][1].text == "- first\n- second")
values.ignoreUsers, values.ignoreGuilds, values.ignoreChannels = nil, nil, nil
local pickers = require("lib.ignore-pickers")
pickers.open_users()
local users = sheets[#sheets]
assert(#users.spec.items == 2 and users.spec.items[2].items[1].text == "Friend")
users.handler("toggle:1")
assert(values.ignoreUsers == "101" and users.spec.items[2].items[2].text == "✓")
users.handler("toggle:1")
assert(values.ignoreUsers == "")
pickers.open_guilds()
sheets[#sheets].handler("toggle:1")
assert(values.ignoreGuilds == "201")
pickers.open_channels()
sheets[#sheets].handler("guild:1")
local channels = sheets[#sheets]
assert(channels.spec.title == "Guild One" and channels.spec.items[1].items[1].text == "#general")
channels.handler("toggle:1")
assert(values.ignoreChannels == "301")
print("message-logger ok")
