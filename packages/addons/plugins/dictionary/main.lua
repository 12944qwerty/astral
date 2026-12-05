local lookup = require("lib.lookup")
local pronunciation = require("lib.pronunciation")
local vocabulary = require("lib.vocabulary")
local words = require("lib.words")
local t = astral.i18n.t
local SheetItemType, SheetColor = astral.SheetItemType, astral.SheetColor

local ROW_BACKGROUND = 0x1FFFFFFF

local function reader_language()
	return (tostring(astral.i18n.locale or ""):match("^(%a+)") or "en"):lower()
end

local function toast(text)
	astral.ui.toast(t("DICTIONARY"), text)
end

local function note(text)
	return { type = SheetItemType.Text, text = text, color = SheetColor.Muted }
end

local function action_row(label, action, icon, fields)
	local row = {
		type = SheetItemType.Row,
		background = ROW_BACKGROUND,
		radius = 12,
		padding = 14,
		spacing = 12,
		action = action,
		items = {
			icon and { type = SheetItemType.Icon, name = icon, size = 20 } or false,
			{ type = SheetItemType.Text, text = label, bold = true, grow = true, lines = 1 },
		},
	}
	for key, value in pairs(fields or {}) do
		row[key] = value
	end
	return row
end

local function word_row(label, action, subtitle, long_action)
	return {
		type = SheetItemType.Column,
		background = ROW_BACKGROUND,
		radius = 12,
		padding = 14,
		spacing = 2,
		action = action,
		long_action = long_action,
		items = {
			{ type = SheetItemType.Text, text = label, bold = true, lines = 1 },
			subtitle and subtitle != "" and { type = SheetItemType.Text, text = subtitle, color = SheetColor.Muted, size = 13, lines = 2 } or false,
		},
	}
end

local function meaning_items(entry)
	local items = {}
	for _, meaning in ipairs(entry.meanings) do
		items[#items + 1] = { type = SheetItemType.Text, text = meaning.part_of_speech, color = SheetColor.Muted, bold = true, size = 13 }
		for position, sense in ipairs(meaning.senses) do
			items[#items + 1] = { type = SheetItemType.Text, text = $"{position}. {sense.definition}" }
			if sense.example then
				items[#items + 1] = { type = SheetItemType.Text, text = t("EXAMPLE", { example = sense.example }), color = SheetColor.Muted, size = 13 }
			end
		end
		items[#items + 1] = { type = SheetItemType.Spacer, size = 6 }
	end
	items[#items + 1] = { type = SheetItemType.Text, text = t("SOURCE", { source = entry.source }), color = SheetColor.Muted, size = 12 }
	return items
end

local function definition_sheet(word, state)
	local entry = state.entry
	local items = {}
	if state.loading then
		items[1] = note(t("LOADING"))
	elseif not entry then
		items[1] = note(t("NOT_FOUND"))
	else
		if entry.phonetic then
			items[1] = { type = SheetItemType.Text, text = entry.phonetic, color = SheetColor.Muted, size = 15 }
		end
		for _, item in ipairs(meaning_items(entry)) do
			items[#items + 1] = item
		end
		local saved = vocabulary.has(word)
		items[#items + 1] = { type = SheetItemType.Spacer, size = 8 }
		items[#items + 1] = action_row(t("PLAY"), "play", "voice_normal")
		items[#items + 1] = action_row(saved and t("SAVED") or t("SAVE"), "save", saved and "star" or "star_outline")
	end
	return { title = entry and entry.word or word, items = items }
end

local function play(entry)
	pronunciation.find_recording(entry.word, reader_language(), function(recording)
		local url = recording or entry.audio
		if not url or not astral.audio.stream(url, { title = entry.word }) then
			toast(t("NO_RECORDING"))
		end
	end)
end

local function open_definition(word)
	local state = { loading = true }
	local sheet
	sheet = astral.ui.sheet(definition_sheet(word, state), function(action)
		local entry = state.entry
		if action == "play" and entry then
			play(entry)
		elseif action == "save" and entry then
			local first = entry.meanings[1] and entry.meanings[1].senses[1]
			if not vocabulary.toggle(word, first and first.definition or "") then
				toast(t("REMOVED"))
			end
			sheet:update(definition_sheet(word, state))
		end
	end)
	lookup.look_up(word, reader_language(), function(entry)
		state.loading, state.entry = false, entry
		sheet:update(definition_sheet(word, state))
	end)
end

local function open_words(list)
	local items = {}
	for index, word in ipairs(list) do
		items[#items + 1] = word_row(word, $"word:{index}")
	end
	local sheet
	sheet = astral.ui.sheet({ title = #list > 0 and t("PICK_WORD") or t("NO_WORDS"), items = items }, function(action)
		local index = tonumber(action:match("^word:(%d+)$"))
		if index and list[index] then
			sheet:close()
			open_definition(list[index])
		end
	end)
end

local function vocabulary_sheet()
	local saved = vocabulary.words()
	local items = { note(#saved > 0 and t("VOCABULARY_HINT") or t("VOCABULARY_EMPTY")) }
	for index, entry in ipairs(saved) do
		items[#items + 1] = word_row(entry.word, $"open:{index}", entry.gloss, $"remove:{index}")
	end
	return { title = t("VOCABULARY"), items = items }, saved
end

local function open_vocabulary()
	local spec, saved = vocabulary_sheet()
	local sheet
	sheet = astral.ui.sheet(spec, function(action)
		local verb, index = action:match("^(%a+):(%d+)$")
		local entry = index and saved[tonumber(index)]
		if not entry then
			return
		end
		if verb == "open" then
			sheet:close()
			open_definition(entry.word)
		elseif verb == "remove" then
			vocabulary.toggle(entry.word, entry.gloss)
			toast(t("REMOVED"))
			spec, saved = vocabulary_sheet()
			sheet:update(spec)
		end
	end)
end

local function message_text(node)
	local message = node:message()
	return message and type(message.content) == "string" and message.content or ""
end

astral.ui.message_action(t("DEFINE_WORDS"), function(node)
	open_words(words.words_in(message_text(node)))
end, { icon = "res://ic_mana_book_check", when = |node| -> message_text(node):find("%S") != nil })

astral.commands.register({
	name = "define",
	description = t("DEFINE_DESC"),
	options = { { name = "word", description = t("WORD_DESC"), type = astral.OptionType.String, required = true } },
	execute = function(args)
		local word = tostring(args.word or ""):match("^%s*(.-)%s*$")
		if word != "" then
			open_definition(word)
		end
		return nil
	end,
})

astral.commands.register({
	name = "vocabulary",
	description = t("VOCABULARY_DESC"),
	execute = function()
		open_vocabulary()
		return nil
	end,
})
