local NBSP = "\u{A0}"
local APPROX = "≈"

local function scale(factor)
	return |value| -> value * factor
end

local UNITS = {
	mm = { quantity = "length", system = "metric", to_base = scale(0.001) },
	cm = { quantity = "length", system = "metric", to_base = scale(0.01) },
	m = { quantity = "length", system = "metric", to_base = scale(1), spaced_only = true },
	km = { quantity = "length", system = "metric", to_base = scale(1000) },
	["in"] = { quantity = "length", system = "imperial", to_base = scale(0.0254), attached_only = true },
	ft = { quantity = "length", system = "imperial", to_base = scale(0.3048) },
	yd = { quantity = "length", system = "imperial", to_base = scale(0.9144) },
	mi = { quantity = "length", system = "imperial", to_base = scale(1609.344) },
	g = { quantity = "mass", system = "metric", to_base = scale(0.001), case_sensitive = true },
	kg = { quantity = "mass", system = "metric", to_base = scale(1) },
	oz = { quantity = "mass", system = "imperial", to_base = scale(0.028349523125) },
	lb = { quantity = "mass", system = "imperial", to_base = scale(0.45359237) },
	ml = { quantity = "volume", system = "metric", to_base = scale(0.001) },
	l = { quantity = "volume", system = "metric", to_base = scale(1), attached_only = true },
	floz = { quantity = "volume", system = "imperial", to_base = scale(0.0295735295625) },
	gal = { quantity = "volume", system = "imperial", to_base = scale(3.785411784) },
	kmh = { quantity = "speed", system = "metric", to_base = scale(1) },
	mph = { quantity = "speed", system = "imperial", to_base = scale(1.609344) },
	c = { quantity = "temperature", system = "metric", to_base = |value| -> value },
	f = { quantity = "temperature", system = "imperial", to_base = |value| -> (value - 32) * 5 / 9 },
}

local ALIASES = {
	mm = { "millimetres", "millimetre", "millimeters", "millimeter", "mm" },
	cm = { "centimetres", "centimetre", "centimeters", "centimeter", "cm" },
	km = { "kilometres", "kilometre", "kilometers", "kilometer", "km" },
	m = { "metres", "metre", "meters", "meter", "m" },
	["in"] = { "inches", "inch", "in" },
	ft = { "feet", "foot", "ft" },
	yd = { "yards", "yard", "yds", "yd" },
	mi = { "miles", "mile", "mi" },
	kg = { "kilograms", "kilogram", "kilos", "kilo", "kgs", "kg" },
	g = { "grams", "gram", "g" },
	oz = { "ounces", "ounce", "oz" },
	lb = { "pounds", "pound", "lbs", "lb" },
	ml = { "millilitres", "millilitre", "milliliters", "milliliter", "ml" },
	l = { "litres", "litre", "liters", "liter", "l" },
	floz = { "fl. oz", "fl.oz", "fl oz", "floz", "fluid ounces", "fluid ounce" },
	gal = { "gallons", "gallon", "gal" },
	kmh = { "km/h", "kmh", "kph" },
	mph = { "mph" },
	c = { "°c", "℃", "degrees celsius", "degree celsius", "degrees c", "degree c", "celsius" },
	f = { "°f", "℉", "degrees fahrenheit", "degree fahrenheit", "degrees f", "degree f", "fahrenheit" },
}

local SPELLINGS = {}
for key, spellings in pairs(ALIASES) do
	for _, spelling in ipairs(spellings) do
		SPELLINGS[#SPELLINGS + 1] = { text = spelling, key = key }
	end
end
table.sort(SPELLINGS, |a, b| -> #a.text > #b.text or (#a.text == #b.text and a.text < b.text))

local FEET_THEN_INCHES = { "^(%d+) ?feet ?(%d+%.?%d*) ?", "^(%d+) ?foot ?(%d+%.?%d*) ?", "^(%d+) ?ft ?(%d+%.?%d*) ?" }
local INCH_WORDS = { "inches", "inch", "in" }
local PROTECTED = { "```.-```", "`[^`\n]*`", "https?://%S+", "<[^>\n]+>" }

local function is_word_byte(byte)
	return byte != nil and (byte >= 128 or string.char(byte):match("[%w_]") != nil)
end

local function ends_word(text, position)
	local byte = text:byte(position)
	return not (is_word_byte(byte) or byte == 47)
end

local function round(value)
	local magnitude = math.abs(value)
	local decimals = magnitude >= 100 and 0 or magnitude >= 10 and 1 or 2
	local fixed = string.format($"%.{decimals}f", value)
	if fixed:find(".", 1, true) then
		fixed = fixed:gsub("%.?0+$", "")
	end
	return fixed == "-0" and "0" or fixed
end

local function metric_text(quantity, base)
	local size = math.abs(base)
	if quantity == "length" then
		if size < 0.01 then
			return round(base * 1000) .. NBSP .. "mm"
		elseif size < 1 then
			return round(base * 100) .. NBSP .. "cm"
		elseif size < 1000 then
			return round(base) .. NBSP .. "m"
		end
		return round(base / 1000) .. NBSP .. "km"
	elseif quantity == "mass" then
		return size < 1 and round(base * 1000) .. NBSP .. "g" or round(base) .. NBSP .. "kg"
	elseif quantity == "volume" then
		return size < 1 and round(base * 1000) .. NBSP .. "ml" or round(base) .. NBSP .. "L"
	elseif quantity == "speed" then
		return round(base) .. NBSP .. "km/h"
	end
	return round(base) .. NBSP .. "°C"
end

local function feet_and_inches(inches)
	local feet = math.floor(inches / 12)
	local rest = math.floor(inches - feet * 12 + 0.5)
	if rest == 12 then
		feet, rest = feet + 1, 0
	end
	return $"{feet}'{rest}\""
end

local function imperial_text(quantity, base)
	local size = math.abs(base)
	if quantity == "length" then
		local inches = base / 0.0254
		if size < 0.3048 then
			return round(inches) .. NBSP .. "in"
		elseif size < 3.048 then
			return feet_and_inches(inches)
		elseif size < 160.9344 then
			return round(base / 0.3048) .. NBSP .. "ft"
		end
		return round(base / 1609.344) .. NBSP .. "mi"
	elseif quantity == "mass" then
		local pounds = base / 0.45359237
		return math.abs(pounds) < 1 and round(pounds * 16) .. NBSP .. "oz" or round(pounds) .. NBSP .. "lb"
	elseif quantity == "volume" then
		local ounces = base / 0.0295735295625
		return math.abs(ounces) < 128 and round(ounces) .. NBSP .. "fl" .. NBSP .. "oz" or round(ounces / 128) .. NBSP .. "gal"
	elseif quantity == "speed" then
		return round(base / 1.609344) .. NBSP .. "mph"
	end
	return round(base * 9 / 5 + 32) .. NBSP .. "°F"
end

local function wanted(system, target)
	return target == "both" or system != target
end

local function parse_number(raw)
	if raw:match(",%d%d%d$") then
		return tonumber((raw:gsub(",", "")))
	end
	return tonumber((raw:gsub(",", ".")))
end

local function unit_at(text, position)
	local lower = text:sub(position, position + 24):lower()
	for _, spelling in ipairs(SPELLINGS) do
		if lower:sub(1, #spelling.text) == spelling.text and ends_word(text, position + #spelling.text) then
			return spelling.key, text:sub(position, position + #spelling.text - 1)
		end
	end
	return nil
end

local function conversion(key, raw, value, spaced, target)
	local unit = UNITS[key]
	if not wanted(unit.system, target) then
		return nil
	elseif unit.attached_only and spaced and raw == key then
		return nil
	elseif unit.spaced_only and not spaced and raw == key then
		return nil
	elseif unit.case_sensitive and raw != raw:lower() then
		return nil
	end
	local base = unit.to_base(value)
	return unit.system == "imperial" and metric_text(unit.quantity, base) or imperial_text(unit.quantity, base)
end

local function inch_word_end(text, lower, position)
	for _, word in ipairs(INCH_WORDS) do
		if lower:sub(position, position + #word - 1) == word and ends_word(text, position + #word) then
			return position + #word
		end
	end
	return nil
end

local function spelled_feet_and_inches(text, position)
	local lower = text:lower()
	for _, pattern in ipairs(FEET_THEN_INCHES) do
		local feet, inches, after = lower:match(pattern .. "()", position)
		local finish = feet and inch_word_end(text, lower, after)
		if finish then
			return feet, inches, finish
		end
	end
	return nil
end

local function marked_feet_and_inches(text, position)
	local feet, inches, finish = text:match("^(%d+)' ?(%d+%.?%d*)''()", position)
	if feet then
		return feet, inches, finish
	end
	return text:match("^(%d+)' ?(%d+%.?%d*)\"()", position)
end

local function compound_at(text, position, target)
	local feet, inches, finish = marked_feet_and_inches(text, position)
	if not feet then
		feet, inches, finish = spelled_feet_and_inches(text, position)
	end
	if not feet or not wanted("imperial", target) then
		return nil
	end
	return finish, metric_text("length", (tonumber(feet) * 12 + tonumber(inches)) * 0.0254)
end

local function measurement_at(text, position, target)
	local finish, converted = compound_at(text, position, target)
	if finish then
		return finish, converted
	end
	local raw_number, after = text:match("^(%-?%d+[.,]?%d*)()", position)
	if not raw_number or raw_number:match("[.,]$") then
		return nil
	end
	local spaced = text:sub(after, after) == " "
	local unit_start = spaced and after + 1 or after
	local key, raw = unit_at(text, unit_start)
	local value = parse_number(raw_number)
	if not key or not value then
		return nil
	end
	converted = conversion(key, raw, value, spaced, target)
	return converted and unit_start + #raw, converted
end

local function starts_number(text, position)
	local byte = text:byte(position)
	local previous = text:byte(position - 1)
	local digit = byte and byte >= 48 and byte <= 57
	local minus = byte == 45 and text:sub(position + 1, position + 1):match("%d")
	return (digit or minus) and not (is_word_byte(previous) or previous == 46)
end

local function convert_plain(text, target)
	local out, position, changed = {}, 1, false
	while position <= #text do
		local finish, converted
		if starts_number(text, position) then
			finish, converted = measurement_at(text, position, target)
		end
		if finish then
			out[#out + 1] = text:sub(position, finish - 1) .. " (" .. APPROX .. NBSP .. converted .. ")"
			position, changed = finish, true
		else
			local next_start = position + 1
			while next_start <= #text and not text:sub(next_start, next_start):match("[%d%-]") do
				next_start += 1
			end
			out[#out + 1] = text:sub(position, next_start - 1)
			position = next_start
		end
	end
	return changed and table.concat(out) or text
end

local function protected_ranges(text)
	local ranges = {}
	for _, pattern in ipairs(PROTECTED) do
		local start = 1
		while true do
			local first, last = text:find(pattern, start)
			if not first then
				break
			end
			ranges[#ranges + 1] = { first, last }
			start = last + 1
		end
	end
	table.sort(ranges, |a, b| -> a[1] < b[1] or (a[1] == b[1] and a[2] > b[2]))
	return ranges
end

local function convert_text(text, target)
	local out, position, changed = {}, 1, false
	local function plain(until_position)
		if until_position < position then
			return
		end
		local part = text:sub(position, until_position)
		local next = convert_plain(part, target)
		changed = changed or next != part
		out[#out + 1] = next
	end
	for _, range in ipairs(protected_ranges(text)) do
		if range[1] >= position then
			plain(range[1] - 1)
			out[#out + 1] = text:sub(range[1], range[2])
			position = range[2] + 1
		end
	end
	plain(#text)
	return changed and table.concat(out) or text
end

local IMPERIAL_REGIONS = { US = true, LR = true, MM = true }

local function system_for_locale(locale)
	local region = tostring(locale or ""):match("[-_](%a%a)")
	return region and IMPERIAL_REGIONS[region:upper()] and "imperial" or "metric"
end

local function target_system(setting, locale)
	return setting == "auto" and system_for_locale(locale) or setting
end

return { convert_text = convert_text, system_for_locale = system_for_locale, target_system = target_system }
