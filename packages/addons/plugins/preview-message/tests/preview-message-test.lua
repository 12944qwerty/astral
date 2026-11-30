local build, press, gateway, watch, opened, selector
local timers = {}
local text = "hello **world**"
astral = {
	log = function() end,
	i18n = {
		t = function(key)
			return key
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		me = function()
			return nil
		end,
		channel_guild = function(channel)
			return channel == "31" and "32" or nil
		end,
		guild = function(id)
			assert(id == "32")
			return {
				roles = {
					["33"] = { position = 3, color = 0x010203 },
					["34"] = { position = 7, colors = { primary_color = 0xDDAAFF } },
					["35"] = { position = 8, color = 0 },
				},
			}
		end,
		member = function(guild, id)
			assert(guild == "32" and id == "1")
			return { nick = "Server name", roles = { "33", "35", "34" } }
		end,
		user = function(id)
			return { id = id, username = "me" }
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	ui = {
		composer = function(fn)
			watch = fn
		end,
		refresh = function() end,
		composer_text = function()
			return text
		end,
		sheet = function(spec)
			opened = spec
			return { close = function() end }
		end,
		insert = function(target, fn, on_press)
			selector, build, press = target, fn, on_press
		end,
	},
}
dofile(arg[1])

assert(selector.id == "composer.expressions" and selector.path == "^")
local button = build()
assert(button and button.width == 32 and button.action == "preview")
text = "   "
assert(build() == nil)
text = "hello **world**"
watch("hello")
gateway({ type = "READY", data = { user = { id = "1" } } })
press({})
assert(opened and opened.title == "MESSAGE_PREVIEW")
local row = opened.items[1]
assert(row.items[1].round and row.items[2].items[2].text == "hello **world**")
assert(row.items[2].items[1].text == "me" and row.items[2].items[1].color == nil)
press({ channel_id = "31" })
local author = opened.items[1].items[2].items[1]
assert(author.text == "Server name" and author.color == 0xDDAAFF)
text = "  "
opened = nil
press({})
assert(opened == nil)
print("preview-message ok")
