package.path = arg[1]:gsub("main.lua$", "?.lua;") .. package.path
local action = nil
local commands = {}
local sheets = {}
local toasts = {}
local streamed = {}
local stored = {}
local pages = {
	["https://api.dictionaryapi.dev/api/v2/entries/en/apple"] = '[{"word":"apple","phonetics":[{"text":"/ˈæp.əl/","audio":"https://api.dictionaryapi.dev/media/apple.mp3"}],"meanings":[{"partOfSpeech":"noun","definitions":[{"definition":"A round fruit.","example":"An apple a day."},{"definition":"A tree."},{"definition":"A colour."},{"definition":"Too many."}]}]}]',
	["https://en.wiktionary.org/api/rest_v1/page/definition/Hund"] = '{"de":[{"partOfSpeech":"Noun","definitions":[{"definition":"<span>dog</span> &amp; hound","examples":["Der <b>Hund</b> bellt."]}]}],"en":[{"partOfSpeech":"Noun","definitions":[{"definition":"unused"}]}]}',
	["https://en.wiktionary.org/api/rest_v1/page/media-list/apple"] = '{"items":[{"title":"File:En-us-apple.ogg"},{"title":"File:Apple.jpg"},{"title":"File:De-apple.ogg"}]}',
	["https://commons.wikimedia.org/w/api.php?action=query&titles=File%3AEn-us-apple.ogg&prop=videoinfo&viprop=derivatives&format=json&origin=*"] = '{"query":{"pages":{"1":{"videoinfo":[{"derivatives":[{"type":"audio/ogg","src":"https://upload.wikimedia.org/a.ogg"},{"type":"audio/mpeg","src":"https://upload.wikimedia.org/a.mp3"}]}]}}}}',
}
astral = {
	i18n = { locale = "de-AT", t = function(key, values)
		return values and (key .. ":" .. tostring(values.example or values.source)) or key
	end },
	SheetItemType = { Text = "text", Row = "row", Column = "column", Icon = "icon", Spacer = "spacer" },
	SheetColor = { Muted = "muted" },
	OptionType = { String = "string" },
	json = require("pluto:json"),
	time = { now_ms = || -> 1000 + #toasts },
	storage = {
		get = function(key, fallback)
			return stored[key] or fallback
		end,
		set = function(key, value)
			stored[key] = value
		end,
	},
	net = {
		request = function(spec, fn)
			local body = pages[spec.url]
			fn(body and { status = 200, body = body } or { status = 404 })
		end,
	},
	audio = {
		stream = function(url, options)
			streamed[#streamed + 1] = { url = url, title = options.title }
			return true
		end,
	},
	ui = {
		toast = function(_, text)
			toasts[#toasts + 1] = text
		end,
		message_action = function(label, callback, options)
			action = { label = label, callback = callback, options = options }
		end,
		sheet = function(spec, handler)
			local sheet = { spec = spec, handler = handler }
			function sheet:update(next)
				self.spec = next
			end
			function sheet:close()
				self.closed = true
			end
			sheets[#sheets + 1] = sheet
			return sheet
		end,
	},
	commands = {
		register = function(command)
			commands[command.name] = command
		end,
	},
}
dofile(arg[1])

local words = require("lib.words")
local found = words.words_in("Look it up: `code` https://x.io <@123> :smile: NASA's apple, Apple and naïve café ```block``` it's")
assert(table.concat(found, ",") == "look,it,up,nasa's,apple,and,naïve,café,it's")
assert(table.concat(words.words_in("NASA rocks"), ",") == "NASA,rocks")
assert(#words.words_in("a b c") == 0)

local definitions = require("lib.definitions")
assert(definitions.strip_markup("<i>x</i>&nbsp;&amp;  y") == "x & y")
assert(definitions.read_free_dictionary("x", {}) == nil)

local function texts(spec)
	local list = {}
	for _, item in ipairs(spec.items) do
		if item.type == astral.SheetItemType.Text then
			list[#list + 1] = item.text
		elseif item.type == astral.SheetItemType.Row then
			list[#list + 1] = "row:" .. item.action
		end
	end
	return table.concat(list, "|")
end

local node = { message = || -> { content = "an apple" } }
assert(action.label == "DEFINE_WORDS" and action.options.when(node) == true)
assert(action.options.when({ message = || -> { content = "  " } }) == false)
action.callback(node)
local picker = sheets[#sheets]
assert(picker.spec.title == "PICK_WORD" and #picker.spec.items == 2)
picker.handler("word:2", "")
assert(picker.closed)

local definition = sheets[#sheets]
assert(definition.spec.title == "apple")
assert(texts(definition.spec) == "/ˈæp.əl/|noun|1. A round fruit.|EXAMPLE:An apple a day.|2. A tree.|3. A colour.|SOURCE:Free Dictionary API|row:play|row:save")
definition.handler("save", "")
assert(stored.vocabulary[1].word == "apple" and stored.vocabulary[1].gloss == "A round fruit.")
assert(definition.spec.items[#definition.spec.items].items[1].name == "star")
definition.handler("play", "")
assert(streamed[1].url == "https://upload.wikimedia.org/a.mp3" and streamed[1].title == "apple")

commands.define.execute({ word = "  Hund " })
local german = sheets[#sheets]
assert(texts(german.spec) == "Noun|1. dog & hound|EXAMPLE:Der Hund bellt.|SOURCE:Wiktionary|row:play|row:save")
german.handler("play", "")
assert(toasts[#toasts] == "NO_RECORDING")

commands.define.execute({ word = "zzzz" })
assert(texts(sheets[#sheets].spec) == "NOT_FOUND")

commands.vocabulary.execute({})
local saved = sheets[#sheets]
assert(saved.spec.title == "VOCABULARY" and saved.spec.items[2].action == "open:1")
saved.handler("remove:1", "")
assert(#stored.vocabulary == 0 and toasts[#toasts] == "REMOVED")
assert(texts(saved.spec) == "VOCABULARY_EMPTY")

print("dictionary ok")
