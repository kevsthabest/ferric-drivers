//! Offline reducer for a possible opt-in foreground recovery supervisor.
//! Not linked into a DOS binary. No clock, hardware, IRQ or credential access.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State { Watching, Parking, Parked, Rejoining, Recovered, Stopped }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Event {
    IdleOrTraffic,
    ConfirmedPeerLoss,
    ParkVerified,
    FreshAttemptReady,
    RejoinVerified,
    UserDisconnect,
    FaultOrTimeout,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action { None, ParkThroughExistingGate, RejoinThroughExistingGate, Stop }

fn step(state: State, event: Event) -> (State, Action) {
    use Action::*;
    use Event::*;
    use State::*;
    match (state, event) {
        (Stopped | Recovered, _) => (state, None),
        (_, UserDisconnect | FaultOrTimeout) => (Stopped, Stop),
        (Watching, ConfirmedPeerLoss) => (Parking, ParkThroughExistingGate),
        (Parking, ParkVerified) => (Parked, None),
        (Parked, FreshAttemptReady) => (Rejoining, RejoinThroughExistingGate),
        (Rejoining, RejoinVerified) => (Recovered, None),
        (_, IdleOrTraffic | ConfirmedPeerLoss) => (state, None),
        // Do not confer a successful transition on a stale or out-of-order result.
        _ => (Stopped, Stop),
    }
}

#[cfg(test)]
mod tests {
    use super::{step, Action, Event, State};
    use Action::*;
    use Event::*;
    use State::*;

    const EVENTS: [Event; 7] = [IdleOrTraffic, ConfirmedPeerLoss, ParkVerified,
        FreshAttemptReady, RejoinVerified, UserDisconnect, FaultOrTimeout];

    #[test]
    fn idle_does_not_mean_lost() {
        assert_eq!(step(Watching, IdleOrTraffic), (Watching, None));
    }

    #[test]
    fn only_verified_park_and_fresh_attempt_can_rejoin() {
        assert_eq!(step(Watching, ConfirmedPeerLoss), (Parking, ParkThroughExistingGate));
        assert_eq!(step(Parking, ParkVerified), (Parked, None));
        assert_eq!(step(Parked, FreshAttemptReady), (Rejoining, RejoinThroughExistingGate));
        assert_eq!(step(Rejoining, RejoinVerified), (Recovered, None));
        for s in [Watching, Parking, Rejoining] {
            assert_eq!(step(s, FreshAttemptReady), (Stopped, Stop));
        }
    }

    #[test]
    fn repeats_cannot_issue_a_second_hardware_request() {
        for s in [Parking, Parked, Rejoining] {
            assert_eq!(step(s, ConfirmedPeerLoss), (s, None));
        }
        for s in [Recovered, Stopped] {
            for event in EVENTS { assert_eq!(step(s, event), (s, None)); }
        }
    }

    #[test]
    fn manual_disconnect_or_fault_does_not_auto_retry() {
        for s in [Watching, Parking, Parked, Rejoining] {
            for e in [UserDisconnect, FaultOrTimeout] {
                assert_eq!(step(s, e), (Stopped, Stop));
            }
        }
    }

    #[test]
    fn never_treat_a_stale_success_as_connected() {
        for s in [Watching, Parking, Parked] {
            assert_eq!(step(s, RejoinVerified), (Stopped, Stop));
        }
    }
}
