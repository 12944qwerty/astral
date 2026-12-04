local stored, inserts, sheets, toasts, requests, confirms = {}, {}, {}, {}, {}, {}
local media, dismissed = { "https://media.tenor.com/a.gif" }, 0

local function sheet_handle(spec, handler)
	local handle = { spec = spec, handler = handler, closed = false }
	function handle.update(_, next_spec)
		handle.spec = next_spec
	end
	function handle.close()
		handle.closed = true
	end
	sheets[#sheets + 1] = handle
	return handle
end

astral = {
	i18n = {
		t = |key, fields| -> fields and fields.name and ($"{key}:{fields.name}") or key,
	},
	storage = {
		get = |key| -> stored[key],
		set = function(key, value)
			stored[key] = value
		end,
	},
	ui = {
		insert = function(selector, build, press)
			inserts[selector.id] = { build = build, press = press }
		end,
		media_under = function(identifier)
			assert(identifier == "gif-sheet")
			return media
		end,
		sheet = sheet_handle,
		toast = function(title)
			toasts[#toasts + 1] = title
		end,
		confirm = function(spec, callback)
			confirms[#confirms + 1] = { spec = spec, callback = callback }
		end,
		dismiss = function()
			dismissed += 1
		end,
	},
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
	},
	toasts = { error = function() end },
	SheetItemType = { Row = "row", Text = "text", Image = "image", Input = "input", Buttons = "buttons" },
	SheetColor = { Muted = "muted" },
	ButtonStyle = { Secondary = "secondary", Danger = "danger" },
	Direction = { Row = "row" },
	InsertNodeType = { View = "view", Text = "text", Image = "image" },
	InsertPosition = { Start = "start" },
	Justify = { Center = "center" },
	Align = { Center = "center" },
}
dofile(arg[1])

local add = inserts["gif-sheet-copy-link"]
assert(add.build({}).action == "add")
add.press({}, "add")
local chooser = sheets[1]
assert(chooser.spec.footer[1].type == astral.SheetItemType.Input)
chooser.handler("create", "  Reactions  ")
assert(chooser.closed and toasts[1] == "ADDED_TO:Reactions")
assert(stored.collections[1].name == "Reactions" and stored.collections[1].gifs[1] == media[1])

media = { "https://media.tenor.com/b.gif" }
add.press({}, "add")
sheets[2].handler("add:1")
assert(#stored.collections[1].gifs == 2 and stored.collections[1].gifs[1] == media[1])
add.press({}, "add")
sheets[3].handler("add:1")
assert(toasts[3] == "REMOVED_FROM:Reactions" and #stored.collections[1].gifs == 1)

media = {}
assert(add.build({}) == nil)

local open = inserts["gif-favorites-search-open"]
assert(open.build({}).position == astral.InsertPosition.Start)
open.press({ channel_id = "42" }, "collections")
local list = sheets[#sheets]
assert(list.spec.items[1].text == "HOLD_TO_DELETE")
assert(list.spec.items[2].action == "open:1" and list.spec.items[2].long_action == "delete:1")
list.handler("open:1")
local collection = sheets[#sheets]
assert(collection.spec.title == "Reactions" and collection.spec.items[1].text == "HOLD_TO_REMOVE")
assert(collection.spec.items[2].items[1].action == "gif:1" and collection.spec.items[2].items[1].long_action == "remove:1")
collection.handler("gif:1")
assert(requests[1].options.path == "/channels/42/messages")
assert(requests[1].options.body.content == "https://media.tenor.com/a.gif" and dismissed == 1)

open.press({ channel_id = "42" }, "collections")
sheets[#sheets].handler("open:1")
collection = sheets[#sheets]
collection.handler("edit")
collection.handler("gif:1")
assert(#stored.collections[1].gifs == 0 and #requests == 1)

collection.handler("delete")
confirms[1].callback(true)
assert(#stored.collections == 0)
list = sheets[#sheets]
assert(list.spec.items[1].text == "EMPTY" and list.spec.footer[1].action == "create")

list.handler("create", " Memes ")
assert(stored.collections[1].name == "Memes" and #stored.collections[1].gifs == 0)
assert(list.spec.items[2].action == "open:1")
list.handler("create", "memes")
assert(#stored.collections == 1)

media = { "https://media.tenor.com/c.gif" }
add.press({}, "add")
sheets[#sheets].handler("add:1")
open.press({ channel_id = "42" }, "collections")
sheets[#sheets].handler("open:1")
sheets[#sheets].handler("remove:1")
assert(#stored.collections[1].gifs == 0 and #requests == 1)

open.press({ channel_id = "42" }, "collections")
sheets[#sheets].handler("delete:1")
confirms[2].callback(true)
assert(#stored.collections == 0)
print("gif-collections ok")
