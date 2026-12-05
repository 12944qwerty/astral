local SENSES_PER_MEANING = 3
local ENTITIES = { nbsp = " ", amp = "&", lt = "<", gt = ">", quot = '"', ["#39"] = "'" }

local function text(value)
	return type(value) == "string" and value or ""
end

local function list(value)
	return type(value) == "table" and value or {}
end

local function strip_markup(html)
	local plain = text(html):gsub("<[^>]+>", ""):gsub("&(#?%w+);", |name| -> ENTITIES[name] or $"&{name};")
	return (plain:gsub("%s+", " "):match("^%s*(.-)%s*$"))
end

local function read_free_dictionary(word, body)
	local entries = type(body) == "table" and body[1] and body or {}
	local meanings, phonetic, audio = {}, nil, nil
	for _, entry in ipairs(entries) do
		phonetic = phonetic or (text(entry.phonetic) != "" and entry.phonetic or nil)
		for _sound_index, sound in ipairs(list(entry.phonetics)) do
			phonetic = phonetic or (text(sound.text) != "" and sound.text or nil)
			audio = audio or (text(sound.audio) != "" and sound.audio or nil)
		end
		for _meaning_index, meaning in ipairs(list(entry.meanings)) do
			local senses = {}
			for _sense_index, sense in ipairs(list(meaning.definitions)) do
				if text(sense.definition) != "" and #senses < SENSES_PER_MEANING then
					senses[#senses + 1] = { definition = sense.definition, example = text(sense.example) != "" and sense.example or nil }
				end
			end
			if #senses > 0 then
				meanings[#meanings + 1] = { part_of_speech = text(meaning.partOfSpeech), senses = senses }
			end
		end
	end
	if #meanings == 0 then
		return nil
	end
	return { word = text(entries[1].word) != "" and entries[1].word or word, phonetic = phonetic, audio = audio, meanings = meanings, source = "Free Dictionary API" }
end

local function wiktionary_usages(body, language)
	if type(body) != "table" then
		return {}
	end
	if type(body[language]) == "table" then
		return body[language]
	end
	local first = nil
	for code, usages in pairs(body) do
		if type(usages) == "table" and (first == nil or code < first) then
			first = code
		end
	end
	return first and body[first] or {}
end

local function read_wiktionary(word, body, language)
	local meanings = {}
	for _, usage in ipairs(wiktionary_usages(body, language)) do
		local senses = {}
		for _sense_index, sense in ipairs(list(usage.definitions)) do
			local definition = strip_markup(sense.definition)
			if definition != "" and #senses < SENSES_PER_MEANING then
				local example = list(sense.examples)[1]
				senses[#senses + 1] = { definition = definition, example = example and strip_markup(example) or nil }
			end
		end
		if #senses > 0 then
			meanings[#meanings + 1] = { part_of_speech = text(usage.partOfSpeech), senses = senses }
		end
	end
	return #meanings > 0 and { word = word, meanings = meanings, source = "Wiktionary" } or nil
end

return { read_free_dictionary = read_free_dictionary, read_wiktionary = read_wiktionary, strip_markup = strip_markup }
