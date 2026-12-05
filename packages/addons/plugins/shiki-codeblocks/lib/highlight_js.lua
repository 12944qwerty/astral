local FOREGROUND = { light = "#24292e", dark = "#c9d1d9" }

local PALETTE = {
	addition = { "#22863a", "#aff5b4" },
	attr = { "#005cc5", "#79c0ff" },
	built_in = { "#e36209", "#ffa657" },
	comment = { "#6a737d", "#8b949e" },
	deletion = { "#b31d28", "#ffdcd7" },
	doctag = { "#d73a49", "#ff7b72" },
	keyword = { "#d73a49", "#ff7b72" },
	literal = { "#005cc5", "#79c0ff" },
	meta = { "#005cc5", "#79c0ff" },
	name = { "#22863a", "#7ee787" },
	number = { "#005cc5", "#79c0ff" },
	operator = { "#005cc5", "#79c0ff" },
	quote = { "#22863a", "#7ee787" },
	regexp = { "#032f62", "#a5d6ff" },
	section = { "#005cc5", "#1f6feb" },
	string = { "#032f62", "#a5d6ff" },
	symbol = { "#e36209", "#ffa657" },
	title = { "#6f42c1", "#d2a8ff" },
	type = { "#d73a49", "#ff7b72" },
	variable = { "#005cc5", "#79c0ff" },
}

local SCOPES = {
	{ "comment", "comment" },
	{ "comment.block.documentation storage.type.class", "doctag" },
	{ "keyword, storage, keyword.control", "keyword" },
	{ "storage.type, support.type", "type" },
	{ "keyword.operator", "operator" },
	{ "string", "string" },
	{ "string.regexp", "regexp" },
	{ "constant.numeric", "number" },
	{ "constant.language, constant.character.escape", "literal" },
	{ "constant.other.symbol, constant.other.key", "symbol" },
	{ "entity.name.function, entity.name.class, entity.name.type, entity.name.namespace", "title" },
	{ "support.function, support.class, support.macro, variable.function", "built_in" },
	{ "variable.language, variable.other.constant, constant.other", "variable" },
	{ "entity.other.attribute-name, support.type.property-name, meta.object-literal.key", "attr" },
	{ "entity.name.tag, entity.name.selector", "name" },
	{ "meta.preprocessor, meta.annotation, entity.name.function.preprocessor", "meta" },
	{ "markup.heading, entity.name.section", "section" },
	{ "markup.quote", "quote" },
	{ "markup.inserted", "addition" },
	{ "markup.deleted", "deletion" },
}

local function hex(color)
	return string.format("#%06x", color & 0xFFFFFF)
end

local themes = {}

local function theme(light, background)
	local key = $"{light and "light" or "dark"}:{background}"
	if themes[key] then
		return themes[key]
	end
	local column = light and 1 or 2
	local rules = {}
	for _, entry in ipairs(SCOPES) do
		rules[#rules + 1] = { scope = entry[1], settings = { foreground = PALETTE[entry[2]][column] } }
	end
	rules[#rules + 1] = { scope = "markup.bold", settings = { fontStyle = "bold" } }
	rules[#rules + 1] = { scope = "markup.italic", settings = { fontStyle = "italic" } }
	themes[key] = astral.json.encode({
		type = light and "light" or "dark",
		colors = {
			["editor.background"] = hex(background),
			["editor.foreground"] = FOREGROUND[light and "light" or "dark"],
		},
		tokenColors = rules,
	})
	return themes[key]
end

local function preferred(preference, language, found)
	if preference == "always" then
		return true
	end
	if preference == "primary" then
		return found or language == ""
	end
	if preference == "secondary" then
		return not found and language != ""
	end
	return false
end

return { theme = theme, preferred = preferred }
