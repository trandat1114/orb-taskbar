namespace OrbTaskbar.Core;

public enum OrbState { Collapsed, Expanded, Searching, Dragging, GamingHidden }

/// <summary>Every way the state may change. There is deliberately no hover trigger.</summary>
public enum OrbTrigger
{
    Click, SearchHotkey, QueryEntered, QueryCleared, Dismiss,
    DragStart, DragEnd, GameEntered, GameExited,
}

public sealed class OrbStateMachine
{
    public OrbState State { get; private set; } = OrbState.Collapsed;
    public event Action<OrbState, OrbState>? Changed;

    public bool IsOpen => State is OrbState.Expanded or OrbState.Searching;

    public bool Fire(OrbTrigger trigger)
    {
        var next = Next(State, trigger);
        if (next == State) return false;
        var previous = State;
        State = next;
        Changed?.Invoke(previous, next);
        return true;
    }

    public static OrbState Next(OrbState state, OrbTrigger trigger)
    {
        if (state == OrbState.GamingHidden)
            return trigger == OrbTrigger.GameExited ? OrbState.Collapsed : state;

        return (state, trigger) switch
        {
            (_, OrbTrigger.GameEntered) => OrbState.GamingHidden,
            (OrbState.Collapsed, OrbTrigger.Click) => OrbState.Expanded,
            (OrbState.Expanded or OrbState.Searching, OrbTrigger.Click) => OrbState.Collapsed,
            (not OrbState.Dragging, OrbTrigger.SearchHotkey) => OrbState.Searching,
            (OrbState.Expanded, OrbTrigger.QueryEntered) => OrbState.Searching,
            (OrbState.Searching, OrbTrigger.QueryCleared) => OrbState.Expanded,
            (OrbState.Expanded or OrbState.Searching, OrbTrigger.Dismiss) => OrbState.Collapsed,
            (not OrbState.Dragging, OrbTrigger.DragStart) => OrbState.Dragging,
            (OrbState.Dragging, OrbTrigger.DragEnd) => OrbState.Collapsed,
            _ => state,
        };
    }
}
