local command, rendered, packed
local archive = "PK\3\4zip"

astral = {
	base64 = base64,
	i18n = { t = |key| -> key },
	time = { iso = || -> "2026-12-04 16:00 UTC", now_ms = || -> 1796189047638 },
	image = {
		measure = |text, size| -> utf8.len(text) * size * 0.5,
		render = function(spec)
			rendered = spec
			return "\137PNG\0binary"
		end,
	},
	diagnostics = {
		environment = || -> {
			astral = "0.2.0",
			commit = "abc1234",
			discord = "357.0 (124376)",
			discord_channel = "canary",
			compatibility = "ready",
			image = "astral.dylib",
			framework = "ElleKit 1.1.3-2",
			binary = "decrypted · min 16.0 · 107 dylibs · UUID 2F7",
			markers = { "120 Hz", "Developer Mode on" },
			plugin_list = {
				{ id = "astral.translate", name = "Translate", enabled = true, failed = true },
				{ id = "astral.other", name = "Other", enabled = false },
			},
		},
		archive = || -> archive,
		pack = function(text)
			packed = text
			return "ASTRAL_DEBUG_COMPRESSED:ast1:" .. text
		end,
	},
	json = {
		encode = function(value)
			if type(value) == "string" then
				return '"' .. value .. '"'
			end
			if type(value) == "table" then
				local parts = {}
				for value as item do
					parts[#parts + 1] = '"' .. tostring(item) .. '"'
				end
				return "[" .. table.concat(parts, ",") .. "]"
			end
			return tostring(value)
		end,
	},
	commands = {
		register = function(spec)
			command = spec
		end,
	},
}

dofile(arg[1])

assert(command.name == "debug" and #command.options == 2, "registers /debug with message and diagnostics")

local reply = command.execute({ message = "  help me  " }, { channel_id = "1" })
assert(reply.send.content == "help me", "trims the note")
assert(#reply.send.files == 1, "only the card without diagnostics")
local file = reply.send.files[1]
assert(file.name == "astral-debug.png" and file.content_type == "image/png", "names the card")
assert(base64.decode(file.data_base64) == "\137PNG\0binary", "keeps the PNG bytes intact")
assert(file.description:find("ast1:", 1, true), "packs the alt text")
assert(packed:find('"channel":"alpha"', 1, true) and packed:find('"build":"124376"', 1, true), "maps canary to alpha")
assert(packed:find('"plugins":"1/2"', 1, true), "counts enabled plugins")

local texts = {}
for rendered.items as item do
	if item.text then
		texts[#texts + 1] = item.text
	end
end
local joined = table.concat(texts, "|")
assert(joined:find("1 failing", 1, true), "flags failing plugins")
assert(joined:find("Developer Mode on", 1, true) and not joined:find("120 Hz", 1, true), "drops refresh-rate markers")
assert(joined:find("ElleKit 1.1.3", 1, true) and not joined:find("1.1.3-2", 1, true), "trims the framework build")
assert(not joined:find("dylibs", 1, true), "drops binary noise")
assert(rendered.items[1].type == astral.ImageItemType.Rect and rendered.width == 432, "draws the card background first")

local with_zip = command.execute({ diagnostics = true }, { channel_id = "1" })
assert(#with_zip.send.files == 2 and base64.decode(with_zip.send.files[2].data_base64) == archive, "attaches the zip")

astral.image.render = || -> nil
astral.diagnostics.archive = || -> nil
assert(command.execute({}, { channel_id = "1" }) == "FAILED", "says so when nothing could be built")
print("debug ok")
