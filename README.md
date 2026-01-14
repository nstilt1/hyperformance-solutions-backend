# Hyperformance Solutions site backend

Backend for the Hyperformance Solutions website. This mainly affects the 
`dashboard` subdomain to use that subdomain to add or change content in the 
root site without needing to manually add pages to the repo. Essentially acts as
a CMS backend.

## Purpose

The main functionality this backend needs to offer is creating, updating, and 
deleting products, projects, and services without *any* database reads required 
to load the website for visitors.

## How it should work

This should work by using a set of Lambda functions to update an S3 bucket with 
a `.json` file, or maybe several files. A POST request will be made to an 
Amplify webhook to trigger a rebuild, but the POST request will likely only be 
performed by the front end code so that it doesn't use any additional runtime on 
the cloud.