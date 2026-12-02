local inserts, patches, presses = {}, {}, {}
local copied, toasts, opened, offered, sheet_spec, sheet_handler = nil, {}, nil, nil, nil, nil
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
		t = function(key)
			return key
		end,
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
		encode = function(text)
			return "B:" .. text
		end,
	},
	net = {
		request = function(options, callback)
			assert(options.url:find("cdn.discordapp.com/emojis/42.png", 1, true))
			callback({ status = 200, body = "", body_base64 = "UE5H" })
		end,
	},
	media = {
		offer_pick = function(bytes, name)
			offered = { bytes = bytes, name = name }
			return true
		end,
	},
	json = {
		decode = function(text)
			return { settings = text, name = text }
		end,
	},
	log = function() end,
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
		emoji = function(id)
			return id == "42" and { id = "42", name = "wave", animated = false } or nil
		end,
		me = function()
			return "1"
		end,
		guilds = function()
			return { { id = "7", name = "Zed" }, { id = "8", name = "Alpha" }, { id = "9", name = "None" } }
		end,
		permissions = function(guild)
			return ({ ["7"] = 1073741824, ["8"] = 8, ["9"] = 0 })[guild]
		end,
	},
	ui = {
		last_press = function()
			return last_press
		end,
		refresh = function()
			refreshes = refreshes + 1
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
			return { close = function() end }
		end,
		dismiss = function()
			return true
		end,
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
assert(#rows == 4 and rows[2].action == "markup" and rows[4].action == "clone")
assert(patches["Copy Emoji Image Link"]().radius == 0)

menu.press({}, "markup")
assert(copied == "<:wave:42>" and toasts[#toasts] == "MARKUP_COPIED")

menu.press({}, "clone")
local names = {}
for _, item in ipairs(sheet_spec.items) do
	if item.type == astral.SheetItemType.Row then
		names[#names + 1] = item.items[1].text
	end
end
assert(#names == 2 and names[1] == "Alpha" and names[2] == "Zed")
sheet_handler("guild:1")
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
		out = out .. string.char(value > 0 and (byte | 0x80) or byte)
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
assert(favorite.build({}).children[1].text == "FAVORITE")
local count = #requests
assert(
	requests[count - 1].options.path == "/stickers/333"
		and requests[count].options.path == "/users/@me/settings-proto/2"
)
answer(count - 1, "Wave")
answer(count, "B:" .. stored_settings)
assert(refreshes == 1)
favorite.press({}, "favorite")
answer(#requests, "B:" .. stored_settings)
local patch = requests[#requests]
assert(patch.options.method == "PATCH")
local written = patch.options.body.settings:sub(3)
assert(written:sub(1, #gifs) == gifs)
assert(
	written:sub(#gifs + 1)
		== field(3, field(1, string.pack("<i8", 333) .. string.pack("<i8", 111) .. string.pack("<i8", 222)))
)
patch.callback({ ok = true, status = 204, body = "" })
assert(toasts[#toasts] == "ADDED_TO_FAVORITES" and favorite.build({}).children[1].text == "UNFAVORITE")
stored_settings = written
favorite.press({}, "favorite")
answer(#requests, "B:" .. stored_settings)
local removed = requests[#requests].options.body.settings:sub(3)
assert(removed:sub(#gifs + 1) == field(3, field(1, string.pack("<i8", 111) .. string.pack("<i8", 222))))
print("expression-tools ok")
