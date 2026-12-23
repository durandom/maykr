-- One verb of the Mux facade is one run of this script: one process and one
-- connection to the server. Its arguments (rex.args), which the adapter
-- hands in on standard input, never on the command line:
--
--   op         survey | start | send | stop
--   namespace  the namespace of the mux
--   prefix     what the labels of the sessions in question start with
--   label      start: the label of the new session
--   window     start: the label of its window
--   command    start: the program and its arguments
--   env        start: variables for the program, the session token among them
--   text       send: what to hand to the session
--
-- A session of vega's is a session whose label starts with the prefix. Its
-- program runs in the one terminal the adapter made. That terminal's label
-- is the namespace and the id of the server instance that started it; a
-- terminal someone added by hand does not count. The session is
--
--   running  until the terminal says how its program exited,
--   exited   when the program is over and the terminal still there,
--   lost     when the terminal is from an earlier instance of the server:
--            a restarted server restores its sessions with a shell in place
--            of each program, and that shell is not the session,
--   stopped  when the terminal is gone and the session still there.

local a = rex.args
local SHELL = "com.superlogical.terminal.shell"

local function fail(what, err)
  error(what .. ": " .. tostring(err), 0)
end

-- Whether a call failed because what it named is no longer there.
local function gone(err)
  local text = tostring(err)
  return text:find("code=not_found)", 1, true) ~= nil
    or text:find("code=session_not_found)", 1, true) ~= nil
end

-- The label of a terminal the adapter makes on this instance of the server.
local function terminal_label()
  local status, err = rex.call("server.status")
  if status == nil then fail("server.status", err) end
  return a.namespace .. " " .. status.instance_id
end

local function survey(prefix)
  local mine = terminal_label()
  local earlier = a.namespace .. " "
  local list, err = rex.call("session.list")
  if list == nil then fail("session.list", err) end
  local found = {}
  for _, s in ipairs(list.sessions or {}) do
    if s.label:sub(1, #prefix) == prefix then
      local entry = { session_id = s.session_id, label = s.label, state = "stopped" }
      local here = true
      local _, e1 = rex.call("session.attach", { session_id = s.session_id })
      if e1 ~= nil then
        if not gone(e1) then fail("session.attach", e1) end
        here = false
      end
      local blocks, e2
      if here then
        blocks, e2 = rex.call("session.list_blocks", { session_id = s.session_id })
        if blocks == nil then
          if not gone(e2) then fail("session.list_blocks", e2) end
          here = false
        end
      end
      if here then
        for _, b in ipairs(blocks.blocks or {}) do
          if b.flavor ~= SHELL then
            -- Not a terminal.
          elseif b.label == mine then
            local p, e3 = rex.call("block.method",
              { session_id = s.session_id, block_id = b.block_id, method = "process" })
            -- The program is over when the terminal says how it exited,
            -- and not before: its process may not be there yet, or not be
            -- readable.
            if p == nil then
              if not gone(e3) then fail("process", e3) end
            elseif p.last_exit == nil then
              entry.state = "running"
              entry.block_id = b.block_id
            elseif entry.state ~= "running" then
              entry.state = "exited"
              entry.exit_code = p.last_exit.exit_code
            end
          elseif b.label:sub(1, #earlier) == earlier and entry.state == "stopped" then
            entry.state = "lost"
          end
        end
        table.insert(found, entry)
      end
    end
  end
  return found
end

local function running(found)
  local live = {}
  for _, s in ipairs(found) do
    if s.state == "running" then table.insert(live, s) end
  end
  return live
end

if a.op == "survey" then
  return { sessions = survey(a.prefix) }
end

if a.op == "start" then
  local found = survey(a.prefix)
  if #running(found) > 0 then return { started = false } end
  -- What is left of an earlier session under the id makes room.
  for _, s in ipairs(found) do
    local _, err = rex.call("session.destroy", { session_id = s.session_id })
    if err ~= nil and not gone(err) then fail("session.destroy", err) end
  end
  local made, err = rex.call("session.create", {
    label = a.label,
    initial_windows = { {
      window_label = a.window,
      layout = rex.layout.block{
        flavor = SHELL,
        label = terminal_label(),
        options = {
          -- The program itself, not a shell around it and not `login`,
          -- which would swallow its exit code.
          shell = "none",
          login = false,
          command = a.command,
          env = a.env,
          -- The terminal stays when the program is over: it is the record
          -- of how the program ended.
          exit = { on_completion = false },
        },
      },
    } },
  })
  if made == nil then fail("session.create", err) end
  return { started = true }
end

if a.op == "send" then
  local live = running(survey(a.prefix))
  for _, s in ipairs(live) do
    local _, e1 = rex.call("block.event", {
      session_id = s.session_id,
      block_id = s.block_id,
      event = { type = "paste", payload = { text = a.text } },
    })
    if e1 ~= nil then fail("paste", e1) end
    local _, e2 = rex.call("block.method", {
      session_id = s.session_id,
      block_id = s.block_id,
      method = "write",
      args = { data = "\r" },
    })
    if e2 ~= nil then fail("the text is typed and not entered", e2) end
  end
  return { sent = #live > 0 }
end

if a.op == "stop" then
  local live = running(survey(a.prefix))
  for _, s in ipairs(live) do
    -- Closing the terminal hangs up its program. The session stays, empty:
    -- it is the record that a session under the id was stopped.
    local _, err = rex.call("block.close", { session_id = s.session_id, block_id = s.block_id })
    if err ~= nil and not gone(err) then fail("block.close", err) end
  end
  return { stopped = #live }
end

fail("op", "no such verb: " .. tostring(a.op))
