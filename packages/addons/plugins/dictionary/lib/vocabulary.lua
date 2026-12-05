local KEY = "vocabulary"

local function valid(entry)
	return type(entry) == "table" and type(entry.word) == "string" and type(entry.gloss) == "string" and type(entry.saved_at) == "number"
end

local function words()
	local stored = astral.storage.get(KEY, {})
	local list = {}
	for _, entry in ipairs(type(stored) == "table" and stored or {}) do
		if valid(entry) then
			list[#list + 1] = entry
		end
	end
	table.sort(list, |a, b| -> a.saved_at > b.saved_at)
	return list
end

local function has(word)
	for _, entry in ipairs(words()) do
		if entry.word == word then
			return true
		end
	end
	return false
end

local function toggle(word, gloss)
	local saved = has(word)
	local kept = saved and {} or { { word = word, gloss = gloss, saved_at = astral.time.now_ms() } }
	for _, entry in ipairs(words()) do
		if entry.word != word then
			kept[#kept + 1] = entry
		end
	end
	astral.storage.set(KEY, kept)
	return not saved
end

return { words = words, has = has, toggle = toggle }
