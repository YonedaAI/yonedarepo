//! The account authority's commands, by family. Each family's handler matches its own enum.
pub(crate) use super::op_profile::{AvatarOp, FavoriteOp, GitHubOp, NameOp};
use crate::ops::op_names;
use crate::storage::string;
use serde::Deserialize;
use serde_json::Value;
use yoneda_core::{Error, Result};

op_names! {
    pub(crate) enum SigninOp {
        Signup = "signup",
        RateLimit = "auth_rate_limit",
        SignupRate = "signup_rate_limit",
        SignupProof = "signup_proof_spend",
        Login = "login",
        Session = "session",
        Logout = "logout",
        Recover = "recover",
        AccountExists = "account_exists",
        WelcomeState = "welcome_state",
        WelcomeSent = "welcome_sent",
        DeviceNoted = "device_noted",
    }
}
op_names! {
    /// Operator access (trusted Worker adapters only): the account's summary for the admin
    /// index, and suspension.
    pub(crate) enum AccessOp {
        Summary = "account_summary",
        ActivityAdmit = "account_activity_admit",
        Suspend = "account_suspend",
        Unsuspend = "account_unsuspend",
        Place = "account_place",
        PlaceNote = "account_place_note",
    }
}
op_names! {
    /// The contact email's verification (tokens, the change, the confirmation), and the daily
    /// limit on contact support's emails.
    pub(crate) enum EmailOp {
        Status = "email_status",
        Token = "email_token",
        Change = "email_change",
        Verify = "email_verify",
        SupportAdmit = "support_admit",
        SupportRelease = "support_release",
    }
}
op_names! {
    /// A forgotten password's emailed link (the request, the link's state, the reset), and a
    /// new recovery code for a signed-in person.
    pub(crate) enum PasswordOp {
        ResetRequest = "password_reset_request",
        ResetStatus = "password_reset_status",
        Reset = "password_reset",
        RecoveryRegenerate = "recovery_regenerate",
    }
}
op_names! {
    pub(crate) enum TokenOp {
        Create = "pat_create",
        List = "pat_list",
        Check = "pat_check",
        Revoke = "pat_revoke",
        AgentRoom = "pat_agent_room",
    }
}
op_names! {
    pub(crate) enum SshOp {
        KeyAdd = "ssh_key_add",
        KeyList = "ssh_key_list",
        KeyCheck = "ssh_key_check",
        KeyRemove = "ssh_key_remove",
        FpClaim = "ssh_fp_claim",
        FpGet = "ssh_fp_get",
        FpRelease = "ssh_fp_release",
    }
}
op_names! {
    pub(crate) enum DeviceOp {
        Create = "device_create",
        Approve = "device_approve",
        Poll = "device_poll",
        Show = "device_show",
    }
}
op_names! {
    /// Sign-in provider identities on the account that holds them.
    pub(crate) enum IdentityOp {
        Signup = "identity_signup",
        Signin = "identity_signin",
        Link = "identity_link",
        List = "identity_list",
        Unlink = "identity_unlink",
        Check = "identity_check",
    }
}
op_names! {
    /// Deleting an account (`closure`).
    pub(crate) enum ClosureOp {
        Plan = "account_closure_plan",
        EndCredentials = "account_credentials_end",
        Close = "account_close",
    }
}
op_names! {
    /// OAuth sign-in attempts and identity claims, each on its own authority instance.
    pub(crate) enum OAuthOp {
        FlowPut = "oauth_flow_put",
        FlowTake = "oauth_flow_take",
        Claim = "identity_claim",
        ClaimGet = "identity_claim_get",
        ClaimRelease = "identity_claim_release",
    }
}
op_names! {
    /// Organization commands any caller may send (each checks what it needs).
    pub(crate) enum OrgOp {
        Create = "org_create",
        Access = "org_access",
        Retired = "org_retired",
        TeamExists = "team_exists",
        HintAdd = "org_hint_add",
        HintRemove = "org_hint_remove",
    }
}
op_names! {
    /// Organization commands for its members: showing it, or managing it as an owner.
    pub(crate) enum OrgMemberOp {
        Show = "org_show",
        Audit = "org_audit",
        Delete = "org_delete",
        MemberPut = "org_member_put",
        MemberRemove = "org_member_remove",
        TeamCreate = "team_create",
        TeamDelete = "team_delete",
        TeamMemberPut = "team_member_put",
        TeamMemberRemove = "team_member_remove",
        HoldShow = "org_hold_show",
        HoldSet = "org_hold_set",
        HoldRelease = "org_hold_release",
    }
}
op_names! {
    /// Legal holds outside an org's own commands: the check a repository's destructive ops
    /// wait for, and operators' holds (trusted Worker adapters only).
    pub(crate) enum HoldOp {
        Check = "hold_check",
        OperatorSet = "hold_operator_set",
        OperatorRelease = "hold_operator_release",
    }
}

op_names! {
    /// The repositories an owner can still restore (trusted Worker adapters only).
    pub(crate) enum DeletedRepoOp {
        Put = "deleted_repo_put",
        Remove = "deleted_repo_remove",
        List = "deleted_repo_list",
    }
}

op_names! {
    /// An organization's audit log: what a source hands over (`Targets`, `Pending`), and the
    /// log itself, on its own authority instance.
    pub(crate) enum AuditOp {
        Targets = "audit_targets",
        Pending = "audit_pending",
        Cursor = "audit_cursor",
        Append = "audit_append",
        Exported = "audit_exported",
        Read = "audit_read",
        Verify = "audit_verify",
        SealNext = "audit_seal_next",
        SealDone = "audit_seal_done",
    }
}

op_names! {
    /// An owner's search directory, on its own authority instance (trusted Worker adapters
    /// only). Everything takes repository ids: there is no way to list what it holds.
    pub(crate) enum SearchOp {
        Put = "search_put",
        Touch = "search_touch",
        Fork = "search_fork",
        Void = "search_void",
        Drop = "search_drop",
        Match = "search_match",
    }
}

op_names! {
    /// Handles (on a handle's own instance, or the account's) and the repository names an
    /// owner holds.
    pub(crate) enum HandleOp {
        Reserve = "handle_reserve",
        Release = "handle_release",
        Lookup = "handle_lookup",
        Set = "handle_set",
        Get = "handle_get",
        RepoClaim = "owned_repo_claim",
        RepoRelease = "owned_repo_release",
        RepoResolve = "owned_repo_resolve",
    }
}

op_names! {
 pub(crate) enum NotificationOp {
 Pending="member_notices_pending",Claim="member_notice_claim",MailBegin="member_notice_mail_begin",Finish="member_notice_finish",
 Identity="notification_identity",Hint="notification_hint",Put="notification_put",List="notifications_list",Read="notifications_read",Dismiss="notification_dismiss",Clear="notifications_clear",
 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum AccountOp {
    Signin(SigninOp),
    Notification(NotificationOp),
    Access(AccessOp),
    Email(EmailOp),
    Password(PasswordOp),
    Token(TokenOp),
    Ssh(SshOp),
    Device(DeviceOp),
    Identity(IdentityOp),
    Avatar(AvatarOp),
    Name(NameOp),
    Favorite(FavoriteOp),
    GitHub(GitHubOp),
    Closure(ClosureOp),
    OAuth(OAuthOp),
    Org(OrgOp),
    OrgMember(OrgMemberOp),
    Hold(HoldOp),
    DeletedRepo(DeletedRepoOp),
    Audit(AuditOp),
    Search(SearchOp),
    Handle(HandleOp),
}

impl AccountOp {
    /// The command's `op`; a name no family knows is `NOT_FOUND`.
    pub(crate) fn parse(command: &Value) -> Result<Self> {
        string(command, "op")?;
        Self::deserialize(&command["op"])
            .map_err(|_| Error::new("NOT_FOUND", "Unknown workspace operation"))
    }

    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Signin(op) => op.name(),
            Self::Notification(op) => op.name(),
            Self::Access(op) => op.name(),
            Self::Email(op) => op.name(),
            Self::Password(op) => op.name(),
            Self::Token(op) => op.name(),
            Self::Ssh(op) => op.name(),
            Self::Device(op) => op.name(),
            Self::Identity(op) => op.name(),
            Self::Avatar(op) => op.name(),
            Self::Name(op) => op.name(),
            Self::Favorite(op) => op.name(),
            Self::GitHub(op) => op.name(),
            Self::Closure(op) => op.name(),
            Self::OAuth(op) => op.name(),
            Self::Org(op) => op.name(),
            Self::OrgMember(op) => op.name(),
            Self::Hold(op) => op.name(),
            Self::DeletedRepo(op) => op.name(),
            Self::Audit(op) => op.name(),
            Self::Search(op) => op.name(),
            Self::Handle(op) => op.name(),
        }
    }

    #[cfg(test)]
    pub(crate) fn all() -> Vec<Self> {
        let mut all: Vec<Self> = SigninOp::ALL.iter().copied().map(Self::Signin).collect();
        all.extend(NotificationOp::ALL.iter().copied().map(Self::Notification));
        all.extend(AccessOp::ALL.iter().copied().map(Self::Access));
        all.extend(EmailOp::ALL.iter().copied().map(Self::Email));
        all.extend(PasswordOp::ALL.iter().copied().map(Self::Password));
        all.extend(TokenOp::ALL.iter().copied().map(Self::Token));
        all.extend(SshOp::ALL.iter().copied().map(Self::Ssh));
        all.extend(DeviceOp::ALL.iter().copied().map(Self::Device));
        all.extend(IdentityOp::ALL.iter().copied().map(Self::Identity));
        all.extend(AvatarOp::ALL.iter().copied().map(Self::Avatar));
        all.extend(NameOp::ALL.iter().copied().map(Self::Name));
        all.extend(FavoriteOp::ALL.iter().copied().map(Self::Favorite));
        all.extend(GitHubOp::ALL.iter().copied().map(Self::GitHub));
        all.extend(ClosureOp::ALL.iter().copied().map(Self::Closure));
        all.extend(OAuthOp::ALL.iter().copied().map(Self::OAuth));
        all.extend(OrgOp::ALL.iter().copied().map(Self::Org));
        all.extend(OrgMemberOp::ALL.iter().copied().map(Self::OrgMember));
        all.extend(HoldOp::ALL.iter().copied().map(Self::Hold));
        all.extend(DeletedRepoOp::ALL.iter().copied().map(Self::DeletedRepo));
        all.extend(AuditOp::ALL.iter().copied().map(Self::Audit));
        all.extend(SearchOp::ALL.iter().copied().map(Self::Search));
        all.extend(HandleOp::ALL.iter().copied().map(Self::Handle));
        all
    }
}
