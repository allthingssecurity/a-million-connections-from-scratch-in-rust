%% The referee for chapter 13: Erlang, the shortest echo server we could
%% write with gen_tcp. One Erlang process per phone. The socket is
%% {active, once}: the runtime sends the process one message with the
%% bytes that came, then waits until the process asks for the next.
%%
%%   erlc -o OUT echo.erl
%%   erl -noshell -pa OUT -s echo main [PORT [PORTS]]
%%       (127.0.0.1, port 10000, 1 port)
%%
%% Once a second it prints what it holds.
-module(echo).
-export([main/0, main/1]).

main() -> main([]).

main(Args) ->
    {Port, Ports} = case [list_to_integer(atom_to_list(A)) || A <- Args] of
                        [] -> {10000, 1};
                        [P] -> {P, 1};
                        [P, N] -> {P, N}
                    end,
    [spawn(fun() -> listen(Port + K) end) || K <- lists:seq(0, Ports - 1)],
    io:format("erlang echo: listening on 127.0.0.1:~b, ~b port(s), "
              "OTP ~s, erts ~s~n",
              [Port, Ports, erlang:system_info(otp_release),
               erlang:system_info(version)]),
    report().

listen(Port) ->
    {ok, L} = gen_tcp:listen(Port, [binary, {ip, {127, 0, 0, 1}},
                                    {active, false}, {reuseaddr, true},
                                    {backlog, 1024}]),
    accept(L).

%% Takes every phone that calls one port and gives it a process of its own.
accept(L) ->
    {ok, S} = gen_tcp:accept(L),
    Pid = spawn(fun() -> receive go -> echo(S) end end),
    ok = gen_tcp:controlling_process(S, Pid),
    Pid ! go,
    accept(L).

%% One phone's whole life: ask for one message, send it back, ask again.
echo(S) ->
    ok = inet:setopts(S, [{active, once}]),
    receive
        {tcp, S, Data} -> gen_tcp:send(S, Data), echo(S);
        {tcp_closed, S} -> ok;
        {tcp_error, S, _} -> gen_tcp:close(S)
    end.

report() ->
    timer:sleep(1000),
    io:format("erlang echo: processes ~b, ports ~b, schedulers ~b; "
              "memory ~b KiB, of which processes ~b KiB~n",
              [erlang:system_info(process_count),
               erlang:system_info(port_count),
               erlang:system_info(schedulers_online),
               erlang:memory(total) div 1024,
               erlang:memory(processes) div 1024]),
    report().
