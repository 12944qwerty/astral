local MAX_WORDS = 40
local NOISE = { "```.-```", "`[^`]*`", "<[@#&!a:]*[%w_:]*%d+>", "https?://%S+", ":[%w_~]+:" }
local WORD = "[%a\128-\255][%a\128-\255'%-]*"

local function words_in(content)
	local text = type(content) == "string" and content or ""
	for _, pattern in ipairs(NOISE) do
		text = text:gsub(pattern, " ")
	end
	text = text:gsub("\226\128\153", "'")
	local seen, words = {}, {}
	for match in text:gmatch(WORD) do
		local word = match:gsub("['%-]+$", "")
		local key = word:lower()
		if #word >= 2 and not seen[key] then
			seen[key] = true
			words[#words + 1] = word == word:upper() and word:find("%a") and word or key
			if #words == MAX_WORDS then
				break
			end
		end
	end
	return words
end

return { words_in = words_in }
