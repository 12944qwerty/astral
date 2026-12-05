local inserts, patches, presses = {}, {}, {}
local copied, toasts, opened, offered, sheet_spec, sheet_handler = nil, {}, nil, nil, nil, nil
local offers_supported = true
local timers = {}
local requests, last_press, refreshes = {}, nil, 0
local stored_settings
local function run()
	local pending = timers
	timers = {}
	for _, fn in ipairs(pending) do
		fn()
	end
end
astral = {
	i18n = {
		t = |key| -> key,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	base64 = {
		decode = function(text)
			if text:sub(1, 2) == "B:" then
				return text:sub(3)
			end
			return text == "UE5H" and "PNG" or nil
		end,
		encode = |text| -> $"B:{text}",
	},
	net = {
		request = function(options, callback)
			assert(options.url:find("cdn.discordapp.com/emojis/42.png", 1, true) or options.url == "https://media.discordapp.net/stickers/333.png?size=320")
			callback({ status = 200, body = "", body_base64 = "UE5H" })
		end,
	},
	media = {
		offer_pick = function(bytes, name)
			offered = { bytes = bytes, name = name }
			return offers_supported
		end,
	},
	json = {
		decode = |text| -> { settings = text, name = text, format_type = 1 },
	},
	log = function() end,
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
		emoji = |id| -> id == "42" and { id = "42", name = "wave", animated = false } or nil,
		me = || -> "1",
		guilds = || -> { { id = "7", name = "Zed" }, { id = "8", name = "Alpha" }, { id = "9", name = "None" } },
		permissions = |guild| -> ({ ["7"] = 1073741824, ["8"] = 8, ["9"] = 0 })[guild],
	},
	ui = {
		last_press = || -> last_press,
		refresh = function()
			refreshes += 1
		end,
		insert = function(selector, build, press)
			inserts[selector] = { build = build, press = press }
		end,
		patch = function(selector, fn)
			patches[selector] = fn
		end,
		copy = function(text)
			copied = text
			return true
		end,
		toast = function(_, text)
			toasts[#toasts + 1] = text
		end,
		sheet = function(spec, handler)
			sheet_spec, sheet_handler = spec, handler
			return {
				close = function() end,
				update = function(_, updated)
					sheet_spec = updated
				end,
			}
		end,
		dismiss = || -> true,
		open = function(url)
			opened = url
			return true
		end,
		press = function(id)
			presses[#presses + 1] = id
			return true
		end,
	},
}
dofile(arg[1])

local image, menu = inserts["image:https://cdn.discordapp.com/emojis/"], inserts["Copy Emoji Image Link^"]
assert(menu.build({}) == nil)
assert(patches["Copy Emoji Image Link"]() == nil)
image.build({ key = "42.webp?size=48&animated=true" })
assert(menu.build({}) == nil)
image.build({ key = "42.webp?size=160&animated=true" })
local rows = menu.build({})
assert(#rows == 6 and rows[2].action == "url" and rows[4].action == "markup" and rows[6].action == "clone")
assert(patches["Copy Emoji Image Link"]().radius == 0)

menu.press({}, "url")
assert(copied == "https://cdn.discordapp.com/emojis/42.png?size=128&quality=lossless" and toasts[#toasts] == "URL_COPIED")

menu.press({}, "markup")
assert(copied == "<:wave:42>" and toasts[#toasts] == "MARKUP_COPIED")

menu.press({}, "clone")
local function names()
	local found = {}
	for _, item in ipairs(sheet_spec.items) do
		if item.type == astral.SheetItemType.Row then
			found[#found + 1] = item.items[1].text
		end
	end
	return found
end
local listed = names()
assert(#listed == 2 and listed[1] == "Alpha" and listed[2] == "Zed")
assert(sheet_spec.items[1].action == "search")
sheet_handler("search", "ze")
listed = names()
assert(#listed == 1 and listed[1] == "Zed", "the search filters servers")
sheet_handler("search", "nothing")
assert(#names() == 0 and sheet_spec.items[3].text == "NO_SERVERS_MATCH")
sheet_handler("search", "")
sheet_handler("guild:8")
assert(offered.bytes == "PNG" and offered.name == "wave.png")
run()
assert(opened == "discord://-/guilds/8/settings/emoji")
run()
assert(presses[1] == "Upload Emoji")
local function varint(value)
	local out = ""
	repeat
		local byte = value & 0x7F
		value = value >> 7
		out ..= string.char(value > 0 and (byte | 0x80) or byte)
	until value == 0
	return out
end
local function field(number, payload)
	return varint((number << 3) | 2) .. varint(#payload) .. payload
end
local gifs = field(2, string.rep("g", 300))
stored_settings = gifs .. field(3, field(1, string.pack("<i8", 111) .. string.pack("<i8", 222)))
local function answer(index, body)
	requests[index].callback({ ok = true, status = 200, body = body })
end
local favorite = inserts["sticker-view-more^"]
assert(favorite.build({}) == nil)
last_press = "message.sticker:333"
assert(favorite.build({})[1].children[1].text == "FAVORITE")
local count = #requests
assert(
	requests[count - 1].options.path == "/stickers/333"
		and requests[count].options.path == "/users/@me/settings-proto/2"
)
answer(count - 1, "Big Wave!")
answer(count, $"B:{stored_settings}")
assert(refreshes == 2)
local buttons = favorite.build({})
assert(#buttons == 3 and buttons[2].action == "url" and buttons[3].action == "clone", "stickers get Copy URL and Clone")
local beside_discord = inserts["sticker-favorite^"]
local tools = beside_discord.build({})
assert(#tools == 2 and tools[1].action == "url" and tools[2].position == astral.InsertPosition.End, "the tools follow Discord's own Favorite button")
favorite.press({}, "url")
assert(copied == "https://media.discordapp.net/stickers/333.png?size=320")
favorite.press({}, "clone")
sheet_handler("guild:7")
assert(offered.name == "Big_Wave.png", "sticker names become safe file names")
run()
assert(opened == "discord://-/guilds/7/settings/stickers")
run()
assert(presses[#presses] == "Create Sticker")
offers_supported = false
favorite.press({}, "clone")
sheet_handler("guild:7")
assert(toasts[#toasts] == "STICKER_UPLOADS_UNAVAILABLE", "a device without picker offers says cloning is unavailable")
offers_supported = true
favorite.press({}, "favorite")
answer(#requests, $"B:{stored_settings}")
local patch = requests[#requests]
assert(patch.options.method == "PATCH")
local written = patch.options.body.settings:sub(3)
assert(written:sub(1, #gifs) == gifs)
assert(
	written:sub(#gifs + 1)
		== field(3, field(1, string.pack("<i8", 333) .. string.pack("<i8", 111) .. string.pack("<i8", 222)))
)
patch.callback({ ok = true, status = 204, body = "" })
assert(toasts[#toasts] == "ADDED_TO_FAVORITES" and favorite.build({})[1].children[1].text == "UNFAVORITE")
stored_settings = written
favorite.press({}, "favorite")
answer(#requests, $"B:{stored_settings}")
local removed = requests[#requests].options.body.settings:sub(3)
assert(removed:sub(#gifs + 1) == field(3, field(1, string.pack("<i8", 111) .. string.pack("<i8", 222))))
last_press = nil
assert(beside_discord.build({}) == nil, "no pressed sticker, no tools")
print("expression-tools ok")
