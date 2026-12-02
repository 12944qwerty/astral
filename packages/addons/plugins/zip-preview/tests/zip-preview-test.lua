local actions, sheets, requests = {}, {}, {}
local messages = {}
astral = {
	i18n = {
		t = function(key, vars)
			if key == "PREVIEW_FILE" then
				return "Show Files in " .. vars.name
			elseif key == "FILE_COUNT" then
				return vars.count .. " files"
			end
			return key
		end,
	},
	SheetItemType = { Text = "text", Row = "row" },
	SheetColor = { Muted = "muted" },
	base64 = {
		decode = function(text)
			return text
		end,
	},
	discord = {
		raw_message = function(_, id)
			return messages[id]
		end,
	},
	net = {
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
	},
	ui = {
		message_action = function(label, fn, options)
			actions[#actions + 1] = { label = label, fn = fn, when = options.when }
		end,
		sheet = function(spec)
			local sheet = { spec = spec }
			function sheet:update(next_spec)
				self.spec = next_spec
			end
			sheets[#sheets + 1] = sheet
			return sheet
		end,
	},
}
dofile(arg[1])

local function directory_entry(name, size)
	return string.pack(
		"<I4I2I2I2I2I2I2I4I4I4I2I2I2I2I2I4I4",
		0x02014b50,
		20,
		20,
		0,
		8,
		0,
		0,
		0,
		0,
		size,
		#name,
		0,
		0,
		0,
		0,
		0,
		0
	) .. name
end

local padding = string.rep("x", 100)
local directory = directory_entry("readme.txt", 512)
	.. directory_entry("src/", 0)
	.. directory_entry("src/main.lua", 4096)
local offset = #padding
local zip = padding .. directory .. string.pack("<I4I2I2I2I2I4I4I2", 0x06054b50, 0, 0, 3, 3, #directory, offset, 0)

assert(#actions == 3)
messages["1"] = {
	attachments = {
		{ filename = "photo.png", url = "https://cdn/photo.png" },
		{ filename = "build.apk", url = "https://cdn/build.apk" },
	},
}
local node = { message_id = "1", channel_id = "2" }
assert(actions[1].when(node) == "Show Files in build.apk" and actions[2].when(node) == false)
actions[1].fn(node)
assert(sheets[1].spec.title == "build.apk" and sheets[1].spec.items[1].text == "LOADING")
assert(requests[1].options.headers.Range == "bytes=-65558")
requests[1].callback({
	status = 206,
	body_base64 = zip,
	headers = { ["content-range"] = "bytes 0-" .. (#zip - 1) .. "/" .. #zip },
})
local items = sheets[1].spec.items
assert(items[1].text == "2 files" and #items == 3)
assert(items[2].items[1].text == "readme.txt" and items[2].items[2].text == "512 B")
assert(items[3].items[1].text == "src/main.lua" and items[3].items[2].text == "4.0 KB")

local tail = zip:sub(#zip - 40 + 1)
actions[1].fn(node)
requests[2].callback({
	status = 206,
	body_base64 = tail,
	headers = { ["content-range"] = "bytes " .. (#zip - 40) .. "-" .. (#zip - 1) .. "/" .. #zip },
})
assert(requests[3].options.headers.Range == string.format("bytes=%d-%d", offset, offset + #directory - 1))
requests[3].callback({ status = 206, body_base64 = directory })
assert(sheets[2].spec.items[1].text == "2 files")

actions[1].fn(node)
requests[4].callback({ status = 206, body_base64 = "not a zip", headers = { ["content-range"] = "bytes 0-8/9" } })
assert(sheets[3].spec.items[1].text == "NOT_A_ZIP")
actions[1].fn(node)
requests[5].callback({ status = 404 })
assert(sheets[4].spec.items[1].text == "LOAD_FAILED")
local long = string.rep("a", 80) .. ".zip"
messages["3"] = { attachments = { { filename = long, url = "https://cdn/x.zip" } } }
assert(#actions[1].when({ message_id = "3", channel_id = "2" }) <= 63)
print("zip-preview ok")
