---@meta regex

---@class regex.Pattern
local Pattern = {}

---Returns the groups of the first match (`[0]` is the whole match, named groups by name), or nil.
---@param text string
---@return table<integer|string, string>|nil
function Pattern:match(text) end

---Returns the 1-based start and end of the first match at or after `offset`, or nil.
---@param text string
---@param offset? integer
---@return integer|nil start
---@return integer|nil finish
function Pattern:search(text, offset) end

---Replaces every match with the `g` flag, or the first without it, putting `with` in literally.
---@param text string
---@param with string
---@return string
function Pattern:replace(text, with) end

---Like `replace`, but expands `$1`, `$&`, `$<name>` and `$$` in `with`.
---@param text string
---@param with string
---@return string
function Pattern:substitute(text, with) end

regex = {}

---Compiles a JavaScript-style pattern such as `/(\d+)kg/gi`; a bare pattern has no flags. Raises an error for a pattern it cannot compile.
---@param source string
---@return regex.Pattern
function regex.new(source) end
