pipeline {
    agent any

    stages {
        stage('Format') {
            steps {
                sh 'cargo fmt --all -- --check'
            }
        }
        stage('Lint') {
            steps {
                sh 'cargo clippy --workspace --all-targets -- -D warnings'
            }
        }
        stage('Test') {
            steps {
                sh 'cargo test --workspace'
            }
        }
        stage('Release Smoke Check') {
            steps {
                sh 'cargo build --release -p creatingj-desktop-app'
                sh './target/release/creatingj-studio --smoke-check'
            }
        }
    }
}
