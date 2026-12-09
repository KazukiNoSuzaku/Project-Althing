use althing_domain::{
    user::{DisplayName, Email, Password, Username},
    validation::Validator,
};
use althing_storage::users::{CreateUserError, NewUser};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};

use crate::{
    ApiError, AppState,
    auth::{
        AuthUser, clear_session_cookie, hash_password, hash_token, session_token, start_session,
        verify_password,
    },
    dto::{
        ApiJson, ApiQuery, CurrentUser, LoginRequest, SignupRequest, UsernameAvailability,
        UsernameQuery,
    },
    rate_limit::ClientIp,
};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/signup", post(signup))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/username-available", get(username_available))
}

/// `POST /auth/signup` — creates an account and logs it in.
async fn signup(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SignupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    state.limits().signup_per_ip.hit(&ip)?;
    let mut validator = Validator::new();
    let username = validator.check(Username::parse(&request.username));
    let email = validator.check(Email::parse(&request.email));
    let display_name = validator.check(DisplayName::parse(&request.display_name));
    let password = validator.check(Password::parse_new(request.password));
    validator.finish().map_err(ApiError::Validation)?;

    let (Some(username), Some(email), Some(display_name), Some(password)) =
        (username, email, display_name, password)
    else {
        unreachable!("the validator reported no errors");
    };

    let password_hash = hash_password(password).await?;
    let user = state
        .db()
        .users()
        .create(NewUser {
            username,
            email,
            display_name,
            password_hash,
        })
        .await
        .map_err(|error| match error {
            CreateUserError::UsernameTaken => {
                ApiError::field("username", "That username is taken.")
            }
            CreateUserError::EmailTaken => {
                ApiError::field("email", "An account with this email already exists.")
            }
            CreateUserError::Storage(error) => error.into(),
        })?;

    tracing::info!(user_id = %user.id, username = %user.username, "account created");
    let cookie = start_session(&state, &user.id, &headers).await?;
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, cookie)],
        ApiJson(CurrentUser::from(user)),
    ))
}

/// `POST /auth/login` — with a username or email, and a password.
async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    // Every attempt counts against the address (one machine trying many
    // accounts). Failures also count against the account *from that
    // address*: keyed on the account alone, anyone could lock its owner
    // out with a few wrong passwords.
    state.limits().login_per_ip.hit(&ip)?;
    let user = state.db().users().find_by_login(&request.login).await?;
    // The account, however it was named (username, @username or email).
    let account = user.as_ref().map_or_else(
        || request.login.trim().trim_start_matches('@').to_lowercase(),
        |user| user.id.clone(),
    );
    let failures = format!("{account}|{ip}");
    state.limits().login_per_account.ensure(&failures)?;
    let password_ok = verify_password(
        Password::for_login(request.password),
        user.as_ref().map(|user| user.password_hash.clone()),
    )
    .await?;

    let Some(user) = user.filter(|_| password_ok) else {
        // Over the limit after this one is caught by the next attempt's check.
        let _ = state.limits().login_per_account.check(&failures);
        return Err(ApiError::InvalidCredentials);
    };
    state.limits().login_per_account.forget(&failures);

    let cookie = start_session(&state, &user.id, &headers).await?;
    Ok((
        [(header::SET_COOKIE, cookie)],
        ApiJson(CurrentUser::from(user)),
    ))
}

/// `POST /auth/logout` — ends the current session (if any) and clears the cookie.
async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    if let Some(token) = session_token(&headers) {
        state.db().sessions().delete(&hash_token(&token)).await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            clear_session_cookie(state.config().secure_cookies),
        )],
    ))
}

/// `GET /auth/me` — the logged-in user, or 401.
async fn me(AuthUser { user }: AuthUser) -> ApiJson<CurrentUser> {
    ApiJson(user.into())
}

/// `GET /auth/username-available?username=…` — live feedback while signing up.
async fn username_available(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<UsernameQuery>,
) -> Result<ApiJson<UsernameAvailability>, ApiError> {
    let availability = match Username::parse(&query.username) {
        Err(error) => UsernameAvailability {
            available: false,
            message: Some(error.message),
        },
        Ok(username)
            if state
                .db()
                .users()
                .username_exists(username.as_str())
                .await? =>
        {
            UsernameAvailability {
                available: false,
                message: Some("That username is taken.".to_owned()),
            }
        }
        Ok(_) => UsernameAvailability {
            available: true,
            message: None,
        },
    };
    Ok(ApiJson(availability))
}
