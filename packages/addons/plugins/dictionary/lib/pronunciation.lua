local http = require("lib.requests")

local MAX_TRIES = 3
local AUDIO_EXTENSIONS = { ogg = true, oga = true, wav = true, mp3 = true, flac = true }

local function audio_file(title)
	local extension = title:match("%.(%w+)$")
	return title:sub(1, 5) == "File:" and extension and AUDIO_EXTENSIONS[extension:lower()]
end

local function recording_titles(media, language)
	local preferred, others = {}, {}
	local prefix = $"file:{language:lower()}"
	for _, item in ipairs(type(media) == "table" and type(media.items) == "table" and media.items or {}) do
		local title = type(item) == "table" and type(item.title) == "string" and item.title or ""
		if audio_file(title) then
			local bucket = title:lower():sub(1, #prefix) == prefix and preferred or others
			bucket[#bucket + 1] = title
		end
	end
	for _, title in ipairs(others) do
		preferred[#preferred + 1] = title
	end
	return preferred
end

local function mp3_of(answer)
	local pages = type(answer) == "table" and type(answer.query) == "table" and answer.query.pages or {}
	for _, page in pairs(type(pages) == "table" and pages or {}) do
		for _info_index, info in ipairs(type(page) == "table" and type(page.videoinfo) == "table" and page.videoinfo or {}) do
			for _derivative_index, derivative in ipairs(type(info.derivatives) == "table" and info.derivatives or {}) do
				if derivative.type == "audio/mpeg" and type(derivative.src) == "string" then
					return derivative.src
				end
			end
		end
	end
	return nil
end

local function find_recording(word, language, callback)
	http.json($"https://en.wiktionary.org/api/rest_v1/page/media-list/{http.encode(word)}", function(media)
		local titles = recording_titles(media, language)
		local function attempt(index)
			local title = index <= MAX_TRIES and titles[index]
			if not title then
				callback(nil)
				return
			end
			http.json($"https://commons.wikimedia.org/w/api.php?action=query&titles={http.encode(title)}&prop=videoinfo&viprop=derivatives&format=json&origin=*", function(answer)
				local mp3 = mp3_of(answer)
				if mp3 then
					callback(mp3)
				else
					attempt(index + 1)
				end
			end)
		end
		attempt(1)
	end)
end

return { recording_titles = recording_titles, mp3_of = mp3_of, find_recording = find_recording }
