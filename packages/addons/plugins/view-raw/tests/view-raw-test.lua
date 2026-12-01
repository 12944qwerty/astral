local actions, opened, handler, copied, closed = {}, nil, nil, nil, false
local request, menu_actions, profile
menu_actions = {}
local strings = {
	VIEW_RAW = "View Raw",
	RAW_TITLE = "Raw {type} Data",
	TYPE_MESSAGE = "Message",
	TYPE_CHANNEL = "Channel",
	TYPE_GUILD = "Guild",
	TYPE_USER = "User",
	MESSAGE_CONTENT = "Message Content",
	MESSAGE_DATA = "Message Data",
	COPY_DATA = "Copy data",
	COPY_CONTENT = "Copy content",
	CLOSE = "Close",
	DATA_COPIED = "{type} data copied to clipboard.",
	CONTENT_COPIED = "Raw content copied to clipboard.",
}
astral = {
	log = function() end,
	settings = {},
	i18n = {
		t = function(key)
			return strings[key] or key
		end,
	},
	discord = {
		raw_message = function(channel, message)
			return channel == "9" and message == "1" and { id = "1", content = "**hi**" } or nil
		end,
		request = function(options, callback)
			request = options.path
			callback({ ok = true, body = '{"id":"9"}' })
		end,
	},
	json = {
		decode = function()
			return { id = "9" }
		end,
		encode = function(value, options)
			return (options and options.indent == 2) and ('{"id":"' .. value.id .. '"}') or "?"
		end,
	},
	ui = {
		message_action = function(title, fn, options)
			actions[title] = { fn = fn, options = options }
		end,
		menu_action = function(_, fn, options)
			menu_actions[_] = { fn = fn, options = options }
		end,
		insert = function(_, build, press)
			profile = { build = build, press = press }
		end,
		sheet = function(spec, fn)
			opened, handler = spec, fn
			return {
				close = function()
					closed = true
				end,
			}
		end,
		copy = function(text)
			copied = text
		end,
		toast = function() end,
	},
}
dofile(arg[1])

local action = actions["View Raw"]
assert(action and action.options.icon == "res://astral_code" and action.options.keep_menu)
action.fn({ channel_id = "9", message_id = "1" })
assert(opened.title == "Raw Message Data" and opened.expanded)
assert(opened.items[1].text == "Message Content" and opened.items[2].text == "**hi**")
assert(opened.items[4].text == '{"id":"1"}')
assert(#opened.items[5].buttons == 3 and opened.items[5].buttons[1].style == astral.ButtonStyle.Primary)
handler("copy_data", "")
assert(copied == '{"id":"1"}')
handler("copy_content", "")
assert(copied == "**hi**")
handler("close", "")
assert(closed)
local channel_action = menu_actions.VIEW_RAW_CHANNEL
assert(channel_action and not actions.VIEW_RAW_CHANNEL)
assert(not channel_action.options.when({}) and channel_action.options.when({ channel_id = "9" }))
channel_action.fn({ channel_id = "9" })
assert(request == "/channels/9" and opened.title == "Raw Channel Data")
assert(#opened.items[2].buttons == 2)
local guild_action = menu_actions["View Raw"]
assert(not guild_action.options.when({}) and guild_action.options.when({ guild_id = "9" }))
assert(not guild_action.options.when({ guild_id = "9", channel_id = "8" }))
guild_action.fn({ guild_id = "9" })
assert(request == "/guilds/9" and opened.title == "Raw Guild Data")
assert(profile.build({}) == nil)
local row = profile.build({ author_id = "9" })
profile.press(nil, row.action)
assert(request == "/users/9/profile" and opened.title == "Raw User Data")
print("view-raw ok")
