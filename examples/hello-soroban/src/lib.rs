#![no_std]
use soroban_sdk::{contract, contractimpl, vec, Env, String, Vec};

#[contract]
pub struct HelloContract;

#[contractimpl]
impl HelloContract {
    /// Returns ["Hello", <to>] as a greeting.
    pub fn hello(env: Env, to: String) -> Vec<String> {
        vec![&env, String::from_str(&env, "Hello"), to]
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{vec, Env, String};

    #[test]
    fn test_hello() {
        let env = Env::default();
        let contract_id = env.register(HelloContract, ());
        let client = HelloContractClient::new(&env, &contract_id);

        let words = client.hello(&String::from_str(&env, "Dev"));
        assert_eq!(
            words,
            vec![
                &env,
                String::from_str(&env, "Hello"),
                String::from_str(&env, "Dev"),
            ]
        );
    }
}
