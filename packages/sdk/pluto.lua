local CLOSING_KEYWORDS =
	{ ["then"] = true, ["do"] = true, ["end"] = true, ["else"] = true, ["elseif"] = true, ["until"] = true }

local function long_bracket_end(text, i)
	local equals = text:match("^%[(=*)%[", i)
	if not equals then
		return nil
	end
	local _, finish = text:find("]" .. equals .. "]", i, true)
	return finish or #text
end

local function quoted_end(text, i)
	local quote = text:sub(i, i)
	local j = i + 1
	while j <= #text do
		local character = text:sub(j, j)
		if character == "\\" then
			j = j + 2
		elseif character == quote or character == "\n" then
			return j
		else
			j = j + 1
		end
	end
	return #text
end

local function interpolated_segment(text, i)
	local parts = {}
	local j = i
	while j <= #text do
		local character = text:sub(j, j)
		if character == "\\" and text:sub(j + 1, j + 1) == "{" then
			parts[#parts + 1] = "{"
			j = j + 2
		elseif character == "\\" then
			parts[#parts + 1] = text:sub(j, j + 1)
			j = j + 2
		elseif character == "{" or character == '"' or character == "\n" then
			return table.concat(parts), j, character
		else
			parts[#parts + 1] = character
			j = j + 1
		end
	end
	return table.concat(parts), #text, '"'
end

local function statement_target(text, i)
	local line_start = i
	while line_start > 1 and text:sub(line_start - 1, line_start - 1) ~= "\n" do
		line_start = line_start - 1
	end
	return (text:sub(line_start, i - 1):gsub("^%s+", ""):gsub("%s+$", ""))
end

function OnSetText(_, text)
	local diffs = {}
	local frames = {}
	local depth = 0
	local i = 1

	local function replace(start, finish, replacement)
		diffs[#diffs + 1] = { start = start, finish = finish, text = replacement }
	end

	local function close_lambdas(at, keep_newline)
		while #frames > 0 do
			local frame = frames[#frames]
			if frame.kind ~= "lambda" or frame.depth ~= depth or (keep_newline and not frame.body) then
				return
			end
			replace(at, at - 1, " end")
			frames[#frames] = nil
		end
	end

	local function mark_body()
		local frame = frames[#frames]
		if frame and frame.kind == "lambda" and frame.depth == depth then
			frame.body = true
		end
	end

	local function continue_interpolation(close_at)
		local segment, stop, ending = interpolated_segment(text, close_at + 1)
		if ending == "{" then
			replace(close_at, stop, ') .. "' .. segment .. '" .. tostring(')
		else
			replace(close_at, stop, ') .. "' .. segment .. '")')
			frames[#frames] = nil
		end
		return stop + 1
	end

	while i <= #text do
		local character = text:sub(i, i)
		local pair = text:sub(i, i + 1)
		if pair == "--" then
			local long = long_bracket_end(text, i + 2)
			i = long and long + 1 or (text:find("\n", i, true) or #text + 1)
		elseif character == '"' or character == "'" then
			mark_body()
			i = quoted_end(text, i) + 1
		elseif character == "[" and long_bracket_end(text, i) then
			mark_body()
			i = long_bracket_end(text, i) + 1
		elseif pair == '$"' then
			mark_body()
			local segment, stop, ending = interpolated_segment(text, i + 2)
			if ending == "{" then
				replace(i, stop, '("' .. segment .. '" .. tostring(')
				frames[#frames + 1] = { kind = "interpolation", depth = depth }
			else
				replace(i, stop, '("' .. segment .. '")')
			end
			i = stop + 1
		elseif character == "\n" then
			close_lambdas(i, true)
			i = i + 1
		elseif character == "," or character == ";" then
			close_lambdas(i)
			i = i + 1
		elseif character == "(" or character == "[" or character == "{" then
			mark_body()
			depth = depth + 1
			i = i + 1
		elseif character == ")" or character == "]" or character == "}" then
			close_lambdas(i)
			local frame = frames[#frames]
			if character == "}" and frame and frame.kind == "interpolation" and frame.depth == depth then
				i = continue_interpolation(i)
			else
				depth = depth - 1
				i = i + 1
			end
		elseif character == "|" and text:match("^|[%w_,%s]*|%s*%->", i) then
			local parameters, finish = text:match("^|([%w_,%s]*)|%s*%->()", i)
			replace(i, finish - 1, "function(" .. parameters .. ") return")
			frames[#frames + 1] = { kind = "lambda", depth = depth, body = false }
			i = finish
		elseif text:sub(i, i + 2) == "??=" then
			replace(i, i + 2, "= " .. statement_target(text, i) .. " or")
			i = i + 3
		elseif pair == "??" then
			mark_body()
			replace(i, i + 1, "or")
			i = i + 2
		elseif text:sub(i, i + 2) == "..=" then
			replace(i, i + 2, "= " .. statement_target(text, i) .. " ..")
			i = i + 3
		elseif character:match("[%a_]") then
			local word = text:match("^[%w_]+", i)
			local line = text:match("^[^\n]*", i)
			local subject, _, name, tail = line:match("^for%s+()(.-)%s+as%s+([%w_]+)%s+do()")
			if word == "for" and subject then
				local as_at = i - 1 + line:find("%s+as%s+[%w_]+%s+do", subject)
				replace(i, i + subject - 2, "for _, " .. name .. " in pairs(")
				replace(as_at, i + tail - 2, ") do")
			end
			if CLOSING_KEYWORDS[word] then
				close_lambdas(i)
			else
				mark_body()
			end
			i = i + #word
		elseif character:match("%S") then
			mark_body()
			i = i + 1
		else
			i = i + 1
		end
	end
	close_lambdas(#text + 1)
	return diffs
end
