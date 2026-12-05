local definitions = require("lib.definitions")
local http = require("lib.requests")

local cache = {}

local function look_up(word, language, callback)
	local key = $"{language}:{word:lower()}"
	if cache[key] != nil then
		callback(cache[key] or nil)
		return
	end
	local encoded = http.encode(word)
	http.json($"https://api.dictionaryapi.dev/api/v2/entries/en/{encoded}", function(english)
		local entry = definitions.read_free_dictionary(word, english)
		if entry then
			cache[key] = entry
			callback(entry)
			return
		end
		http.json($"https://en.wiktionary.org/api/rest_v1/page/definition/{encoded}", function(body)
			local found = definitions.read_wiktionary(word, body, language)
			cache[key] = found or false
			callback(found)
		end)
	end)
end

return { look_up = look_up }
